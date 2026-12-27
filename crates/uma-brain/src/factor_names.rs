//! Printed names of white factors: the white skills, the G1 races and the U.A.F. scenario.

use crate::event_advisor::within_one_edit;
use crate::game_catalog::GameCatalog;
use crate::skill_match::normalize_skill_name;
use crate::{BreederContext, BreederPriors};
use serde::Serialize;
use uma_core::{FactorTargetConfig, SkillPrefConfig};

/// Factors of the U.A.F. scenario, as the CN 2.6.0 client prints them
/// (`succession_factor` groups 31011 to 31013, names in `text_data` category 147).
const SCENARIO_FACTORS: [&str; 3] = ["U.A.F.剧本·球类项目", "U.A.F.剧本·格斗项目", "U.A.F.剧本·自由项目"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhiteFactorCategory {
    Skill,
    Race,
    Scenario,
}

/// A white factor a career can roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CatalogFactor<'a> {
    pub name: &'a str,
    pub category: WhiteFactorCategory,
}

/// Identity of a factor name. Factors only exist for the plain grade of a skill, so
/// its circle, which is small and sometimes unread, tells nothing apart.
pub fn factor_key(name: &str) -> String {
    let key = normalize_skill_name(name).to_lowercase();
    match key.trim_end_matches(['○', '◎']) {
        "" => key,
        stem => stem.to_owned(),
    }
}

impl BreederContext {
    /// Score skills like the factors they can leave, relative to a white factor without
    /// a score of its own. That one scores the same with any stars, a scored one its average
    /// over them. A skill the player named counts at least twice as much as the unscored one.
    pub fn score_factors(
        &mut self, catalog: &GameCatalog, priors: &BreederPriors, targets: &FactorTargetConfig, prefs: &SkillPrefConfig,
    ) {
        let average = priors.star_average(self, &targets.star_percent.white.map(|percent| f64::from(percent) / 100.0));
        let unit = f64::from(targets.white_weight.max(1));
        self.default_factor_weight = f64::from(targets.white_weight) / unit;
        let scores: std::collections::BTreeMap<_, _> =
            targets.white_weights.iter().map(|(name, &score)| (factor_key(name), score)).collect();
        for skill in catalog.factor_skills() {
            if let (Ok(group @ 1..), Some(&score)) = (u32::try_from(skill.group_id), scores.get(&factor_key(&skill.name))) {
                self.target_group_weights.insert(group, f64::from(score) * average / unit);
            }
        }
        let at_the_end = prefs.end_only().iter().copied().filter(|&id| prefs.names(id));
        for skill in prefs.wished_skills().chain(at_the_end).filter_map(|id| catalog.skill_by_id(id)) {
            if let Ok(group @ 1..) = u32::try_from(skill.group_id) {
                let weight = self.target_group_weights.entry(group).or_insert(self.default_factor_weight);
                *weight = weight.max(2.0);
            }
        }
    }
}

impl GameCatalog {
    /// The plain grade of every white skill on sale. A skill without a price is never
    /// learned, so it leaves no factor.
    fn factor_skills(&self) -> impl Iterator<Item = &crate::CatalogSkill> {
        self.skills.values().filter(|s| s.rarity == 1 && s.rate == 1 && s.cost > 0 && s.id < 900_000)
    }

    fn white_factors(&self) -> impl Iterator<Item = CatalogFactor<'_>> {
        let skills = self.factor_skills().map(|s| CatalogFactor { name: &s.name, category: WhiteFactorCategory::Skill });
        // 东京优骏（全国德比） is printed as 全国德比, 天王奖（春） in full.
        let races = self.ext.races.values().filter(|r| r.grade == "GⅠ").map(|r| {
            let short = r.name.split_once('（').and_then(|(_, rest)| rest.strip_suffix('）'));
            let name = short.filter(|s| s.chars().count() > 1).unwrap_or(&r.name);
            CatalogFactor { name, category: WhiteFactorCategory::Race }
        });
        let scenario = SCENARIO_FACTORS.map(|name| CatalogFactor { name, category: WhiteFactorCategory::Scenario });
        skills.chain(races).chain(scenario)
    }

    fn factor_names(&self) -> impl Iterator<Item = &str> {
        self.white_factors().map(|f| f.name)
    }

    /// White factors whose printed name contains the query, skills first.
    pub fn search_factors(&self, query: &str, limit: usize) -> Vec<CatalogFactor<'_>> {
        let query = factor_key(query);
        self.white_factors().filter(|f| factor_key(f.name).contains(&query)).take(limit).collect()
    }

    /// The printed name of a white factor read from the screen. None for a name that is
    /// not in the game data or that is as close to two of them.
    pub fn factor_name(&self, read: &str) -> Option<&str> {
        let key = factor_key(read);
        if let Some(name) = self.factor_names().find(|name| factor_key(name) == key) {
            return Some(name);
        }
        if key.chars().count() < 4 {
            return None;
        }
        let mut near = self.factor_names().filter(|name| within_one_edit(&key, &factor_key(name)));
        near.next().filter(|_| near.next().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_from_recorded_lists_resolve_to_the_printed_factor() {
        let catalog = crate::game_data::fixture::packaged_catalog();
        for (read, printed) in [
            ("宝家纪念", "宝冢纪念"),
            ("逆时针", "逆时针○"),
            ("东京赛场○", "东京赛场○"),
            ("全国德比", "全国德比"),
            ("全国泥地德比", "全国泥地德比"),
            ("天王奖（春）", "天王奖（春）"),
            ("天王奖(秋)", "天王奖（秋）"),
            ("游戏到此为止!", "游戏到此为止！"),
            ("比赛的真谛·耐", "比赛的真谛·耐"),
            ("孤狼", "孤狼"),
            ("U.A.F剧本·自由项目", "U.A.F.剧本·自由项目"),
        ] {
            assert_eq!(catalog.factor_name(read), Some(printed), "{read}");
        }
        // One stroke away from two courses, or no factor at all.
        for read in ["中国赛场○", "孤独", "", "○"] {
            assert_eq!(catalog.factor_name(read), None, "{read}");
        }
    }

    #[test]
    fn every_printed_factor_name_has_a_key_of_its_own() {
        let catalog = crate::game_data::fixture::packaged_catalog();
        let mut keys = std::collections::BTreeMap::new();
        for name in catalog.factor_names() {
            assert_eq!(keys.insert(factor_key(name), name), None, "{name}");
        }
        assert_eq!(keys.len(), 294 + 34 + 3);
    }

    #[test]
    fn the_search_offers_every_kind_of_white_factor_and_nothing_else() {
        use WhiteFactorCategory::*;
        let catalog = crate::game_data::fixture::packaged_catalog();
        let search = |query| catalog.search_factors(query, 500);
        for (query, name, category) in [
            ("顺时针", "顺时针○", Skill),
            ("天王奖(春", "天王奖（春）", Race),
            ("全国德比", "全国德比", Race),
            ("uaf剧本·球", "U.A.F.剧本·球类项目", Scenario),
        ] {
            assert!(search(query).contains(&CatalogFactor { name, category }), "{query}");
        }
        // Gold, unique and never learned skills, and a race below G1.
        for query in ["太阳的睿智", "璀璨流星", "无尽渴求", "嘉年华加成", "京都新闻杯"] {
            assert_eq!(search(query), [], "{query}");
        }
        assert_eq!(search("").len(), 331);
        assert_eq!(catalog.search_factors("", 2).len(), 2);
    }
}
