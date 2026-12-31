//! Select among observed event choices using explicit overrides and catalog outcomes.

mod policy;
mod scoring;
mod skill_aliases;

pub use policy::{ObservedEvent, RaceResult};

use std::cmp::Reverse;

use scoring::score;

use uma_core::{EventChoiceConfig, EventRewardMode};

use crate::game_catalog::{
    BuffTier, CatalogEvent, CatalogEventChoice, CatalogEventOutcome, GameCatalog, normalize_title,
};

#[derive(Debug, Clone, Default)]
pub struct EventQuery {
    pub event_id: Option<u32>,
    pub title_ocr: Option<String>,
    /// Printed text in screen order, including rows whose punctuation was uncertain.
    /// Only used to identify a complete set of answers, never to pick a single row.
    pub choice_texts: Vec<String>,
    /// Zero-based positions in the catalog's outer Choices array, in any order.
    pub available_choices: Vec<i64>,
    pub scenario: Option<uma_core::ScenarioKind>,
    pub trainee_id: Option<u32>,
    /// Whose event the page says it is.
    pub owner: Option<crate::EventOwner>,
    pub vital: Option<u16>,
    pub max_vital: Option<u16>,
    pub mood: Option<u8>,
    pub turn: Option<u16>,
    pub five_status: Option<[u16; 5]>,
    pub five_status_limit: Option<[u16; 5]>,
    pub has_illness: Option<bool>,
    pub stat_targets: Option<[u16; 5]>,
    pub stat_priorities: Option<[u8; 5]>,
    pub is_breeder: bool,
    pub curated_skill_ids: Vec<u32>,
    pub banned_skill_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDecision {
    pub select_index: Option<i64>,
    pub known: bool,
    pub matched_event_id: Option<u32>,
    pub source: &'static str,
    pub reason: String,
}

pub struct EventAdvisor;

#[derive(Clone, Copy)]
enum Rows {
    CatalogSubset,
    Visible,
    Observed(ObservedEvent),
}

impl EventAdvisor {
    pub fn advise(
        catalog: &GameCatalog,
        query: &EventQuery,
        cfg: &EventChoiceConfig,
    ) -> EventDecision {
        // An empty catalog lookup has no event to score. Visual callers use
        // advise_observed, where missing rows always require another observation.
        if query.event_id.is_none() && query.title_ocr.is_none() && query.available_choices.is_empty() {
            return EventDecision {
                select_index: None,
                known: false,
                matched_event_id: None,
                source: "unknown",
                reason: "No event supplied for catalog lookup".into(),
            };
        }
        let rows = if query.event_id.is_some() && query.title_ocr.is_none() {
            Rows::CatalogSubset
        } else {
            Rows::Visible
        };
        Self::advise_inner(catalog, query, &[], cfg, EventRewardMode::Smart, rows)
    }

    pub fn advise_with_labels(
        catalog: &GameCatalog,
        query: &EventQuery,
        choice_labels: &[(i64, String)],
        cfg: &EventChoiceConfig,
    ) -> EventDecision {
        Self::advise_with_mode(catalog, query, choice_labels, cfg, EventRewardMode::Smart)
    }

    pub fn advise_with_mode(
        catalog: &GameCatalog,
        query: &EventQuery,
        choice_labels: &[(i64, String)],
        cfg: &EventChoiceConfig,
        mode: EventRewardMode,
    ) -> EventDecision {
        Self::advise_inner(catalog, query, choice_labels, cfg, mode, Rows::Visible)
    }

    /// The visual observer supplies row count independently of which labels were readable.
    pub fn advise_observed(
        catalog: &GameCatalog,
        query: &EventQuery,
        choice_labels: &[(i64, String)],
        cfg: &EventChoiceConfig,
        mode: EventRewardMode,
        observed: ObservedEvent,
    ) -> EventDecision {
        Self::advise_inner(
            catalog,
            query,
            choice_labels,
            cfg,
            mode,
            Rows::Observed(observed),
        )
    }

    fn advise_inner(
        catalog: &GameCatalog,
        query: &EventQuery,
        choice_labels: &[(i64, String)],
        cfg: &EventChoiceConfig,
        mode: EventRewardMode,
        rows: Rows,
    ) -> EventDecision {
        let by_id = query.event_id.and_then(|id| catalog.event_by_id(id));
        let title = query
            .title_ocr
            .as_deref()
            .or_else(|| by_id.map(|e| e.name.as_str()));
        let norm_title = title.map(normalize_title).unwrap_or_default();
        let mut treatment = policy::is_acupuncturist(&norm_title);
        let Some(mut cands) = policy::resolve_rows(catalog, query, rows, by_id, treatment) else {
            return EventDecision::defer("Await complete event rows");
        };
        if matches!(rows, Rows::Observed(_)) && !treatment && query.event_id.is_none() && cands.len() != 1
            && let Some(event) = policy::configured_by_answers(catalog, query, &cands, cfg)
        {
            cands = vec![event];
        }
        let matched_id = match cands.as_slice() {
            [event] => Some(event.id),
            _ => query.event_id,
        };
        let user_choice = |id: u32| {
            let &index = cfg.overrides.get(&id)?;
            let dynamic = cands
                .iter()
                .find(|e| e.id == id && e.choices.len() > query.available_choices.len());
            let target = if let Some(ev) = dynamic {
                let mapping = policy::match_dynamic_choices(ev, &query.available_choices, choice_labels)?;
                let want = usize::try_from(index).ok()?;
                mapping.into_iter().find(|(_, cat_idx)| *cat_idx == want)?.0
            } else {
                query.available_choices.contains(&index).then_some(index)?
            };
            Some(EventDecision {
                select_index: Some(target),
                known: true,
                matched_event_id: Some(id),
                source: "override",
                reason: format!("Configured choice {index} is available for event {id}"),
            })
        };
        let configured = matched_id.and_then(user_choice);
        // A partly read title can still have led to her event.
        treatment |= cands.iter().any(|e| policy::is_acupuncturist(&normalize_title(&e.name)));
        if treatment
            && let Some(decision) = policy::acupuncturist(
                query,
                matched_id,
                configured.clone(),
                matches!(rows, Rows::Observed(_)) || !cands.is_empty(),
            )
        {
            return decision;
        }
        if let Some(decision) = configured {
            return decision;
        }
        if let Rows::Observed(event) = rows
            && event.vitality_rules
            && let Some(decision) = event.vitality_choice(&norm_title, query, matched_id)
        {
            return decision;
        }
        if title.is_some() && matches!(norm_title.as_str(), "新手教程" | "チュートリアル") {
                const SKIP_LABELS: &[&str] = &[
                    "不听取说明",
                    "不聽取說明",
                    "不听说明",
                    "不聽說明",
                    "説明を聞かない",
                    "不需要说明",
                ];
                let mut skips = choice_labels.iter().filter(|(idx, label)| {
                    query.available_choices.contains(idx)
                        && SKIP_LABELS.contains(&normalize_title(label).as_str())
                });
                if let Some((idx, _)) = skips.next()
                    && skips.next().is_none()
                {
                    return EventDecision {
                        select_index: Some(*idx),
                        known: true,
                        matched_event_id: None,
                        source: "tutorial_skip",
                        reason: "Skip scenario tutorial prompt".into(),
                    };
                }
        }
        if matches!(
            mode,
            EventRewardMode::AlwaysFirst | EventRewardMode::AlwaysSecond
        ) {
            let second =
                mode == EventRewardMode::AlwaysSecond && query.available_choices.len() >= 2;
            return EventDecision {
                select_index: Some(i64::from(second)),
                known: true,
                matched_event_id: matched_id,
                source: if second {
                    "fixed_second"
                } else {
                    "fixed_first"
                },
                reason: "Configured fixed event reward mode".into(),
            };
        }
        let avoid_skill_hints = mode == EventRewardMode::SmartAvoidSkills;
        let decide_for_event = |event: &CatalogEvent| {
            if cands.len() > 1
                && let Some(decision) = user_choice(event.id)
            {
                return decision;
            }
            let pairs: Vec<(i64, usize)> = if event.choices.len() > query.available_choices.len()
                && !matches!(rows, Rows::CatalogSubset)
            {
                let Some(mapped) =
                    policy::match_dynamic_choices(event, &query.available_choices, choice_labels)
                else {
                    return EventDecision {
                        select_index: None,
                        known: false,
                        matched_event_id: Some(event.id),
                        source: "unknown",
                        reason: "Dynamic event choice labels could not be mapped uniquely".into(),
                    };
                };
                mapped
            } else {
                query
                    .available_choices
                    .iter()
                    .filter_map(|&ord| Some((ord, usize::try_from(ord).ok()?)))
                    .collect()
            };
            let has_unparsed = pairs.iter().any(|&(_, cat_idx)| {
                event
                    .choices
                    .get(cat_idx)
                    .is_some_and(|outcomes| outcomes.iter().any(|c| c.has_unparsed_effects))
            });
            if has_unparsed {
                return EventDecision {
                    select_index: None,
                    known: false,
                    matched_event_id: Some(event.id),
                    source: "unknown",
                    reason: "Event choice contains unparsed effects".into(),
                };
            }
            let best = pairs
                .iter()
                .filter_map(|&(ord, cat_idx)| {
                    let outcomes = event.choices.get(cat_idx)?;
                    // The catalog supplies no probabilities. Rank an option conservatively with live context.
                    let rank = outcomes
                        .iter()
                        .map(|c| score(c, catalog, cfg.prefer_energy, query, avoid_skill_hints))
                        .min()?;
                    Some((rank, Reverse(ord)))
                })
                .max();
            if let Some((_, Reverse(index))) = best {
                return EventDecision {
                    select_index: Some(index),
                    known: true,
                    matched_event_id: Some(event.id),
                    source: "catalog",
                    reason: format!("Highest ranked available choice for {}", event.name),
                };
            }
            EventDecision {
                select_index: None,
                known: false,
                matched_event_id: Some(event.id),
                source: "unknown",
                reason: "No available choice has a catalog outcome".into(),
            }
        };
        if let [single] = cands.as_slice() {
            let decision = decide_for_event(single);
            if decision.known || query.available_choices.len() != 1 {
                return decision;
            }
        } else if cands.len() > 1 {
            let decisions: Vec<_> = cands.iter().map(|e| decide_for_event(e)).collect();
            if decisions.iter().all(|d| d.known)
                && let Some(first) = decisions.first().and_then(|d| d.select_index)
                && decisions.iter().all(|d| d.select_index == Some(first))
            {
                return EventDecision {
                    select_index: Some(first),
                    known: true,
                    matched_event_id: None,
                    source: "catalog_unanimous",
                    reason: "All matching candidate events agree on choice".into(),
                };
            }
        }
        if query.available_choices.len() == 1 {
            return EventDecision {
                select_index: Some(query.available_choices[0]),
                known: true,
                matched_event_id: matched_id,
                source: "single_choice",
                reason: "Sole available event choice".into(),
            };
        }
        EventDecision {
            select_index: None,
            known: false,
            matched_event_id: matched_id,
            source: "unknown",
            reason: if cands.is_empty() {
                "No unique catalog event matched"
            } else {
                "No available choice has a catalog outcome"
            }
            .into(),
        }
    }
}

pub fn within_one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    if a.len() == b.len() {
        return a.iter().zip(&b).filter(|(x, y)| x != y).count() == 1;
    }
    let (short, long) = if a.len() < b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let (mut i, mut j, mut skipped) = (0, 0, false);
    while i < short.len() && j < long.len() {
        if short[i] == long[j] {
            i += 1;
        } else if skipped {
            return false;
        } else {
            skipped = true;
        }
        j += 1;
    }
    true
}

#[cfg(test)]
mod hint_audit;
#[cfg(test)]
mod regressions;
#[cfg(test)]
mod shipped_events;
#[cfg(test)]
#[path = "event_advisor_scoring_tests.rs"]
mod scoring_tests;
#[cfg(test)]
#[path = "event_advisor_tests.rs"]
mod tests;
