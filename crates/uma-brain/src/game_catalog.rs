//! Read-only indices for the bundled game data.

use std::collections::{BTreeMap, HashMap};

use crate::catalog_ext::CatalogExtensions;
use serde::{Deserialize, Serialize};
pub use crate::game_catalog_events::{
    BuffTier, CatalogEvent, CatalogEventChoice, CatalogEventOutcome,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
pub struct CatalogSkill {
    pub id: u32,
    pub name: String,
    pub group_id: i32,
    pub rarity: i32,
    pub rate: i32,
    pub grade: i32,
    pub cost: i32,
    pub display_order: i32,
    pub category: i32,
}

#[derive(Debug)]
pub(crate) struct TraineeData {
    pub goals: crate::race_planner::CareerGoals,
    pub five_status_bonus: [i16; 5],
}

pub fn normalize_title(title: &str) -> String {
    title.chars().filter(|c| c.is_alphanumeric()).collect()
}

#[derive(Debug, Default)]
pub struct GameCatalog {
    pub(crate) events: BTreeMap<u32, CatalogEvent>,
    /// Collisions retain every matching ID so unique lookup stays strict while contextual lookup can filter.
    titles: HashMap<String, Vec<u32>>,
    pub(crate) skills: BTreeMap<u32, CatalogSkill>,
    pub(crate) ext: CatalogExtensions,
}

/// The scenario list also holds the events that every trainee has.
fn is_common(event: &CatalogEvent) -> bool {
    event.id / 10_000_000 == 40 && (event.id / 1_000).is_multiple_of(10_000)
}

impl GameCatalog {
    pub fn trainee_five_status_bonus(&self, id: u32) -> Option<[i16; 5]> {
        self.ext.trainee_data.get(&id).map(|row| row.five_status_bonus)
    }

    pub fn trainee_goals(&self, id: u32) -> Option<&crate::race_planner::CareerGoals> {
        self.ext.trainee_data.get(&id).map(|row| &row.goals)
    }

    pub fn from_parts(
        events: Vec<CatalogEvent>,
        skills: Vec<CatalogSkill>,
    ) -> Self {
        let events: BTreeMap<_, _> = events.into_iter().map(|e| (e.id, e)).collect();
        let mut titles: HashMap<String, Vec<u32>> = HashMap::new();
        for event in events.values() {
            titles
                .entry(normalize_title(&event.name))
                .or_default()
                .push(event.id);
        }
        Self {
            events,
            titles,
            skills: skills.into_iter().map(|s| (s.id, s)).collect(),
            ext: CatalogExtensions::default(),
        }
    }

    pub fn events_len(&self) -> usize {
        self.events.len()
    }
    pub fn skills_len(&self) -> usize {
        self.skills.len()
    }
    pub fn event_by_id(&self, id: u32) -> Option<&CatalogEvent> {
        self.events.get(&id)
    }
    pub fn skill_by_id(&self, id: u32) -> Option<&CatalogSkill> {
        self.skills.get(&id)
    }
    pub fn find_event_candidates(&self, title: &str) -> Vec<&CatalogEvent> {
        let title = normalize_title(title);
        if title.is_empty() {
            return Vec::new();
        }
        if let Some(ids) = self.titles.get(&title) {
            return ids
                .iter()
                .filter_map(|&id| self.event_by_id(id))
                .collect();
        }
        let len = title.chars().count();
        if len < 3 {
            return Vec::new();
        }
        let mut by_id = BTreeMap::new();
        for (key, ids) in &self.titles {
            if !(key.contains(&title) || title.contains(key.as_str())) {
                continue;
            }
            let other = key.chars().count();
            let common = len.min(other);
            if common >= 4 && common * 4 >= len.max(other) * 3 {
                for &id in ids {
                    if let Some(ev) = self.event_by_id(id) {
                        by_id.insert(id, ev);
                    }
                }
            }
        }
        if by_id.is_empty() {
            let mut fuzzy = self.titles.iter().filter(|(k, _)| k.chars().count() >= 4 && crate::event_advisor::within_one_edit(&title, k));
            match fuzzy.next() {
                Some((_, ids)) if fuzzy.next().is_none() => {
                    return ids.iter().filter_map(|&id| self.event_by_id(id)).collect();
                }
                Some(_) => return Vec::new(),
                None => {}
            }
            let corrected = uma_core::normalize_cn_event_title_ocr(&title);
            if corrected != title
                && let Some(ids) = self.titles.get(&normalize_title(&corrected))
            {
                return ids.iter().filter_map(|&id| self.event_by_id(id)).collect();
            }
        }
        by_id.into_values().collect()
    }

    /// Only the events of the one the page names, when it could be read.
    pub fn find_events_of(&self, owner: Option<crate::EventOwner>, title: &str) -> Vec<&CatalogEvent> {
        use crate::EventOwner;
        let mut found = self.find_event_candidates(title);
        found.retain(|e| owner.is_none_or(|owner| {
            EventOwner::of(e.id) == owner || owner == EventOwner::Trainee && is_common(e)
        }));
        found
    }

    /// The events the page can show. A known title with another number of answers is no known event.
    pub(crate) fn checked_event_context(
        &self,
        title: &str,
        scenario: Option<uma_core::ScenarioKind>,
        trainee_id: Option<u32>,
        owner: Option<crate::EventOwner>,
        choice_count: Option<usize>,
    ) -> Vec<&CatalogEvent> {
        const MAX_VISIBLE_EVENT_ROWS: usize = 5;
        let mut cands = self.find_events_of(owner, title);
        if !cands.is_empty()
            && let Some(n) = choice_count
        {
            let exact: Vec<_> = cands.iter().copied().filter(|e| e.choices.len() == n).collect();
            if !exact.is_empty() {
                cands = exact;
            } else {
                // Dynamic-subset scenario events (e.g. L'Arc "With" [9], GM ancestors [6])
                // list more choices than the UI's 5-row maximum and display a verified subset.
                cands.retain(|e| e.choices.len() > MAX_VISIBLE_EVENT_ROWS);
            }
        }
        if cands.len() <= 1 {
            return cands;
        }
        let scen_code = scenario.and_then(|s| match s {
            uma_core::ScenarioKind::Uaf => Some(7),
            uma_core::ScenarioKind::Unsupported => None,
        });
        let mut by_ctx: Vec<_> = cands
            .into_iter()
            .filter(|e| match e.id / 10_000_000 {
                50 => trainee_id.is_none_or(|tid| tid / 100 == (e.id / 1_000) % 10_000),
                40 => {
                    let mid = (e.id / 1_000) % 10_000;
                    mid == 0 || scen_code == Some(mid)
                }
                _ => true,
            })
            .collect();
        let has_specific = by_ctx
            .iter()
            .any(|e| e.id / 10_000_000 != 40 || (e.id / 1_000) % 10_000 != 0);
        if has_specific {
            by_ctx.retain(|e| !is_common(e));
        }
        // Drop blank-effect duplicate entries when a populated scenario event exists.
        let has_outcomes = |e: &CatalogEvent| {
            e.choices.iter().flatten().any(|c| {
                c.has_unparsed_effects || c.failure.is_some() || c.success_outcome() != CatalogEventOutcome::default()
            })
        };
        if by_ctx.len() > 1 && by_ctx.iter().any(|e| has_outcomes(e)) {
            by_ctx.retain(|e| has_outcomes(e));
        }
        by_ctx
    }
}

#[cfg(test)]
#[path = "game_catalog_tests.rs"]
mod tests;
