//! Events as the page shows them, for choosing an answer in advance.
use crate::catalog_ext::split_tokens;
use crate::game_catalog::GameCatalog;
use crate::game_catalog_events::{CatalogEvent, CatalogEventChoice};
use serde::Serialize;

const MAX_EVENT_SEARCH_RESULTS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventOwner {
    Scenario,
    Trainee,
    Support,
}

#[derive(Debug, Serialize)]
pub struct EventEntry<'a> {
    pub id: u32,
    pub name: &'a str,
    pub owner: EventOwner,
    /// The trainee or the support card. Empty for the scenario.
    pub owner_name: String,
    /// One possible result per row of the game, from top to bottom.
    pub choices: Vec<CatalogEventChoice>,
}

impl EventOwner {
    pub(crate) fn of(id: u32) -> Self {
        match id / 10_000_000 {
            40 => Self::Scenario,
            50 => Self::Trainee,
            _ => Self::Support,
        }
    }

    /// What the page writes above the title.
    pub fn from_page(label: &str) -> Option<Self> {
        match label.trim() {
            "主线事件" => Some(Self::Scenario),
            "养成优俊少女事件" => Some(Self::Trainee),
            "协助卡事件" => Some(Self::Support),
            _ => None,
        }
    }
}

impl GameCatalog {
    fn character_name(&self, character: u32) -> Option<&str> {
        self.ext.trainees.values().chain(self.ext.supports.values())
            .find(|card| card.character_id == character)
            .and_then(|card| card.character_name.as_deref())
    }

    /// The number tells whose event it is: `501016510` belongs to character 1016,
    /// `830154002` to support card 30154 and `809044004` to every card of character 9044.
    fn event_owner(&self, id: u32) -> (EventOwner, String) {
        let owner = id / 1_000;
        let name = |character| self.character_name(character).unwrap_or_default().to_owned();
        (EventOwner::of(id), match id / 10_000_000 {
            40 => String::new(),
            50 | 80 => name(owner % 10_000),
            _ => self.ext.supports.get(&(owner % 100_000)).map_or_else(String::new, |card| {
                format!("{} {}", card.character_name.as_deref().unwrap_or_default(), card.name).trim().to_owned()
            }),
        })
    }

    /// The data lists a hint in Japanese and in Traditional Chinese. The game prints one CN name.
    fn cn_skill_names(&self, names: &mut Vec<String>) {
        let mut seen = std::collections::BTreeSet::new();
        let known: Vec<_> = names.iter().filter_map(|name| self.resolve_event_skill_hint(name))
            .filter(|skill| seen.insert(skill.id)).map(|skill| skill.name.clone()).collect();
        if !known.is_empty() {
            *names = known;
        }
    }

    pub fn event_entry<'a>(&self, event: &'a CatalogEvent) -> EventEntry<'a> {
        let (owner, owner_name) = self.event_owner(event.id);
        EventEntry {
            id: event.id, name: &event.name, owner, owner_name,
            choices: event.choices.iter().filter_map(|results| results.first()).map(|choice| {
                let mut choice = choice.clone();
                self.cn_skill_names(&mut choice.skill_names);
                if let Some(failure) = &mut choice.failure {
                    self.cn_skill_names(&mut failure.skill_names);
                }
                choice
            }).collect(),
        }
    }

    /// Events with a choice whose title or owner holds every word of the query.
    pub fn search_events(&self, query: &str, limit: usize) -> Vec<EventEntry<'_>> {
        let tokens = split_tokens(query);
        self.events.values()
            .filter(|event| event.choices.len() > 1)
            .map(|event| self.event_entry(event))
            .filter(|entry| {
                let text = format!("{} {}", entry.name, entry.owner_name).to_lowercase();
                tokens.iter().all(|token| text.contains(token))
            })
            .take(limit.min(MAX_EVENT_SEARCH_RESULTS))
            .collect()
    }
}
