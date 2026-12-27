//! Per-run UAF training hint objectives. The immutable catalog describes
//! what each support can teach, never what a particular player wants.
use super::CardDatabase;
use crate::GameCatalog;
use uma_core::SkillPrefConfig;

impl CardDatabase {
    /// Without named positive preferences the hint objective is neutral.
    /// Unknown support coverage with an active target remains unresolved.
    pub fn uaf_hint_target(
        &self,
        id: i32,
        prefs: &SkillPrefConfig,
        catalog: Option<&GameCatalog>,
    ) -> Option<f32> {
        let card_type = self.card_type(id)?;
        if card_type >= 5 {
            return Some(0.);
        }
        // Positive policy levels 1..=3 map into the trained nonzero range.
        let wanted = prefs
            .must_buy()
            .iter()
            .copied()
            .map(|id| (id, 1.0_f32))
            .chain(
                prefs
                    .skill_priorities
                    .iter()
                    .filter(|(_, priority)| **priority > 0)
                    .map(|(&id, &p)| (id, 0.25 * f32::from(1 + p.min(3)))),
            )
            .filter(|(id, _)| !prefs.banned_skill_ids.contains(id));
        let mut weight = 0_f32;
        for (target, priority) in wanted {
            let hints = &self.uaf_cards.get(&id)?.hint_skills;
            let family = catalog
                .and_then(|c| c.skill_by_id(target))
                .map(|s| s.group_id)
                .filter(|&group| group > 0);
            if hints.iter().any(|hint| {
                !prefs.banned_skill_ids.contains(hint)
                    && (*hint == target
                        || family.is_some_and(|group| {
                            catalog
                                .and_then(|c| c.skill_by_id(*hint))
                                .is_some_and(|s| s.group_id == group)
                        }))
            }) {
                weight = weight.max(priority);
            }
        }
        Some(weight)
    }
}
