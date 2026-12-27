//! Searchable entries from the bundled game data.
use crate::game_catalog::{CatalogSkill, GameCatalog};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_CARD_SEARCH_RESULTS: usize = 1000;
const MAX_COURSE_SEARCH_RESULTS: usize = 400;
const MAX_SKILL_SEARCH_RESULTS: usize = 500;

#[derive(Debug, Serialize)]
pub struct CatalogCard {
    pub id: u32,
    pub name: String,
    pub nickname: String,
    pub character_id: u32,
    pub character_name: Option<String>,
    pub card_type: Option<u32>,
    pub rarity: Option<u8>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CatalogRaceCourse {
    pub id: u32,
    pub name: String,
    pub grade: String,
    pub distance: u32,
    pub surface: String,
    #[serde(default)]
    pub track: String,
    #[serde(default)]
    pub distance_type: String,
    #[serde(default)]
    pub required_fans: u32,
    /// What the winner gets, before any bonus.
    #[serde(default)]
    pub win_fans: u32,
    #[serde(default)]
    pub turns: Vec<u16>,
}

#[derive(Debug, Default)]
pub(crate) struct CatalogExtensions {
    pub(crate) trainees: BTreeMap<u32, CatalogCard>,
    pub(crate) supports: BTreeMap<u32, CatalogCard>,
    pub(crate) races: BTreeMap<u32, CatalogRaceCourse>,
    pub(crate) trainee_data: BTreeMap<u32, crate::game_catalog::TraineeData>,
    pub(crate) skill_kinds: BTreeMap<u32, crate::SkillKind>,
}

pub(crate) fn split_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn card_matches_tokens(card: &CatalogCard, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let id_str = card.id.to_string();
    let name = card.name.to_lowercase();
    let nick = card.nickname.to_lowercase();
    let chara = card
        .character_name
        .as_deref()
        .unwrap_or("")
        .to_lowercase();
    tokens.iter().all(|tok| {
        id_str.contains(tok) || name.contains(tok) || nick.contains(tok) || chara.contains(tok)
    })
}

fn card_rank_tuple(card: &CatalogCard, tokens: &[String]) -> (u8, u8) {
    let Some(first) = tokens.first() else {
        return (1, 1);
    };
    let exact_id = u8::from(card.id.to_string() != *first);
    let chara_prefix = u8::from(
        !card
            .character_name
            .as_deref()
            .is_some_and(|c| c.to_lowercase().starts_with(first)),
    );
    (exact_id, chara_prefix)
}

impl GameCatalog {
    pub fn trainee_by_id(&self, id: u32) -> Option<&CatalogCard> {
        self.ext.trainees.get(&id)
    }

    pub fn support_card_by_id(&self, id: u32) -> Option<&CatalogCard> {
        self.ext.supports.get(&id)
    }

    pub fn race_by_id(&self, id: u32) -> Option<&CatalogRaceCourse> {
        self.ext.races.get(&id)
    }

    pub fn all_races(&self) -> impl Iterator<Item = &CatalogRaceCourse> {
        self.ext.races.values()
    }

    pub fn set_races_for_test(&mut self, races: Vec<CatalogRaceCourse>) {
        self.ext.races = races.into_iter().map(|r| (r.id, r)).collect();
    }
    pub fn set_support_cards_for_test(&mut self, cards: Vec<CatalogCard>) {
        self.ext.supports = cards.into_iter().map(|c| (c.id, c)).collect();
    }
    pub fn set_trainee_cards_for_test(&mut self, cards: Vec<CatalogCard>) {
        self.ext.trainees = cards.into_iter().map(|c| (c.id, c)).collect();
    }

    pub fn trainees(&self) -> impl Iterator<Item = &CatalogCard> {
        self.ext.trainees.values()
    }

    pub fn search_trainees(&self, query: &str, limit: usize) -> Vec<&CatalogCard> {
        let cap = limit.min(MAX_CARD_SEARCH_RESULTS);
        if cap == 0 {
            return Vec::new();
        }
        let tokens = split_tokens(query);
        let mut hits: Vec<&CatalogCard> = self
            .ext
            .trainees
            .values()
            .filter(|c| card_matches_tokens(c, &tokens))
            .collect();
        hits.sort_by_key(|c| {
            let (exact_id, chara_prefix) = card_rank_tuple(c, &tokens);
            (exact_id, chara_prefix, c.id)
        });
        hits.truncate(cap);
        hits
    }

    pub fn search_support_cards_filtered(
        &self,
        query: &str,
        card_type: Option<u32>,
        rarity: Option<u8>,
        limit: usize,
    ) -> Vec<&CatalogCard> {
        let cap = limit.min(MAX_CARD_SEARCH_RESULTS);
        if cap == 0 {
            return Vec::new();
        }
        let tokens = split_tokens(query);
        let mut hits: Vec<&CatalogCard> = self
            .ext
            .supports
            .values()
            .filter(|c| {
                card_type.is_none_or(|t| c.card_type == Some(t))
                    && rarity.is_none_or(|r| c.rarity == Some(r))
                    && card_matches_tokens(c, &tokens)
            })
            .collect();
        hits.sort_by_key(|c| {
            let (exact_id, chara_prefix) = card_rank_tuple(c, &tokens);
            (
                exact_id,
                std::cmp::Reverse(c.rarity.unwrap_or(0)),
                chara_prefix,
                std::cmp::Reverse(c.id),
            )
        });
        hits.truncate(cap);
        hits
    }

    pub fn search_support_cards(&self, query: &str, limit: usize) -> Vec<&CatalogCard> {
        self.search_support_cards_filtered(query, None, None, limit)
    }
    pub fn search_skills_filtered(
        &self,
        query: &str,
        rarity: Option<u8>,
        category: Option<i32>,
        limit: usize,
    ) -> Vec<&CatalogSkill> {
        let q = query.trim().to_lowercase();
        let cap = limit.min(MAX_SKILL_SEARCH_RESULTS);
        self.skills
            .iter()
            .filter(|(id, row)| {
                rarity.is_none_or(|r| row.rarity == i32::from(r))
                    && category.is_none_or(|c| row.category == c)
                    && (q.is_empty()
                        || id.to_string().contains(&q)
                        || row.name.to_lowercase().contains(&q))
            })
            .take(cap)
            .map(|(_, row)| row)
            .collect()
    }

    pub fn search_courses(&self, query: &str, limit: usize) -> Vec<&CatalogRaceCourse> {
        let q = query.trim().to_lowercase();
        self.ext
            .races
            .iter()
            .filter(|(id, r)| {
                q.is_empty()
                    || id.to_string().contains(&q)
                    || r.name.to_lowercase().contains(&q)
                    || r.grade.to_lowercase().contains(&q)
                    || r.surface.to_lowercase().contains(&q)
                    || r.distance.to_string().contains(&q)
                    || r.track.to_lowercase().contains(&q)
                    || r.distance_type.to_lowercase().contains(&q)
            })
            .take(limit.min(MAX_COURSE_SEARCH_RESULTS))
            .map(|(_, row)| row)
            .collect()
    }

}
