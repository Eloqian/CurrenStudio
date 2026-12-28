use crate::game_catalog::TraineeData;
use crate::race_planner::{CareerGoals, PlaceGoal, StoryRace, catalog_grade};
use crate::support_cards::uaf_cards::Card;
use crate::{
    CardDatabase, CatalogCard, CatalogEvent, CatalogRaceCourse, CatalogSkill, GameCatalog,
};
use crate::skill_types::{SkillKind, icon_color, icon_effect};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use std::collections::BTreeMap;
use uma_core::{RaceSurface, RunningStyle, SkillDistance};

pub const TABLES: [(&str, &str); 5] = [
    ("game_cards", "cards.json"),
    ("game_trainees", "trainees.json"),
    ("game_races", "races.json"),
    ("game_skills", "skills.json"),
    ("game_events", "events.json"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table<T> {
    version: u32,
    client: String,
    entries: Vec<T>,
}

// Required nullable fields distinguish an explicit null from an incomplete row.
pub(crate) fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

struct Identity {
    id: u32,
    name: String,
    chara_id: u32,
    chara: String,
    nickname: String,
}

impl Identity {
    fn catalog(self, card_type: Option<u32>, rarity: Option<u8>) -> Result<CatalogCard, String> {
        if self.name.trim().is_empty() || self.chara_id == 0 || self.chara.trim().is_empty() {
            return Err(format!("incomplete character identity for {}", self.id));
        }
        Ok(CatalogCard {
            id: self.id,
            name: self.name,
            nickname: self.nickname,
            character_id: self.chara_id,
            character_name: Some(self.chara),
            card_type,
            rarity,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CardType {
    Speed,
    Stamina,
    Power,
    Guts,
    Wit,
    Friend,
    Group,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    id: u32,
    name: String,
    chara_id: u32,
    chara: String,
    #[serde(default)]
    nickname: String,
    rarity: u8,
    #[serde(rename = "type")]
    kind: CardType,
    #[serde(deserialize_with = "present")]
    effects: Option<Card>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trainee {
    id: u32,
    name: String,
    chara_id: u32,
    chara: String,
    #[serde(default)]
    nickname: String,
    growth: [i16; 5],
    race_turns: Vec<u16>,
    /// Beside each turn, 0 where the story does not fix one race of the calendar.
    race_ids: Vec<u32>,
    /// Races whose turn depends on the branch of the story, as turn and race.
    branch_races: Vec<Vec<(u16, u32)>>,
    place_goals: Vec<Places>,
    /// Turn and fans.
    fan_goals: Vec<(u16, u32)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Places {
    from: u16,
    turn: u16,
    grade: String,
    rank: u8,
    count: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Race {
    id: u32,
    name: String,
    grade: String,
    track: String,
    surface: String,
    distance: u32,
    distance_type: String,
    fans: u32,
    win_fans: u32,
    turns: Vec<u16>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Skill {
    id: u32,
    name: String,
    group: i32,
    rarity: i32,
    rate: i32,
    grade: i32,
    cost: i32,
    order: i32,
    category: i32,
    icon: u32,
    styles: Vec<RunningStyle>,
    distances: Vec<SkillDistance>,
    surfaces: Vec<RaceSurface>,
}
pub struct GameData {
    pub cards: CardDatabase,
    pub catalog: GameCatalog,
}

fn rows<T: DeserializeOwned>(
    files: &BTreeMap<String, Vec<u8>>,
    name: &str,
    expected_client: &mut Option<String>,
    id: impl Fn(&T) -> u32,
) -> Result<Vec<T>, String> {
    let bytes = files
        .get(name)
        .ok_or_else(|| format!("missing table {name}"))?;
    let table: Table<T> = serde_json::from_slice(bytes).map_err(|e| format!("{name}: {e}"))?;
    if table.version != 1
        || table.client.trim().is_empty()
        || expected_client.as_ref().is_some_and(|v| v != &table.client)
    {
        return Err(format!("{name}: inconsistent table or client version"));
    }
    if expected_client.is_none() {
        *expected_client = Some(table.client);
    }
    if table.entries.first().is_some_and(|row| id(row) == 0)
        || table.entries.windows(2).any(|w| id(&w[0]) >= id(&w[1]))
    {
        return Err(format!("{name}: IDs must be positive, unique and sorted"));
    }
    Ok(table.entries)
}

fn turns(id: u32, values: &[u16]) -> Result<Vec<u16>, String> {
    if values.iter().any(|&t| !(1..=78).contains(&t)) || values.windows(2).any(|w| w[0] >= w[1]) {
        return Err(format!("invalid or duplicated career turn for {id}"));
    }
    Ok(values.iter().map(|t| t - 1).collect())
}

fn story_race(day: u16, race: u32) -> StoryRace {
    (day as u8, (race != 0).then_some(race))
}

impl Trainee {
    fn goals(&self) -> Result<CareerGoals, String> {
        let days = turns(self.id, &self.race_turns)?;
        if self.race_ids.len() != days.len() {
            return Err(format!("invalid career races for trainee {}", self.id));
        }
        let day = |turn: u16| turns(self.id, &[turn]).map(|days| days[0]);
        let branches = self.branch_races.iter().map(|group| {
            group.iter().map(|&(turn, race)| Ok(story_race(day(turn)?, race))).collect()
        }).collect::<Result<_, String>>()?;
        let places = self.place_goals.iter().map(|goal| {
            catalog_grade(&goal.grade)
                .filter(|_| (1..goal.turn).contains(&goal.from) && goal.turn <= 72 && goal.count > 0 && (1..=18).contains(&goal.rank))
                .map(|grade| PlaceGoal { from: goal.from, deadline: goal.turn, grade, rank: goal.rank, count: goal.count })
                .ok_or_else(|| format!("invalid place goal for trainee {}", self.id))
        }).collect::<Result<_, _>>()?;
        let fans = self.fan_goals.iter().map(|&(turn, fans)| Ok((day(turn)? as u8, fans))).collect::<Result<_, String>>()?;
        Ok(CareerGoals {
            races: days.into_iter().zip(&self.race_ids).map(|(day, &race)| story_race(day, race)).collect(),
            branches, places, fans,
        })
    }
}

impl GameData {
    /// Parse all five members of a verified local game data manifest as one dataset.
    pub fn decode(files: &BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let mut client = None;
        let mut skill_kinds = BTreeMap::new();
        let skills = rows(files, "skills.json", &mut client, |row: &Skill| row.id)?
            .into_iter()
            .map(|s| {
                if s.name.trim().is_empty() || s.cost < 0 || s.styles.contains(&RunningStyle::Auto) {
                    return Err(format!("invalid skill {}", s.id));
                }
                skill_kinds.insert(s.id, SkillKind {
                    color: icon_color(s.icon), effect: icon_effect(s.icon), icon: s.icon,
                    styles: s.styles, distances: s.distances, surfaces: s.surfaces,
                });
                Ok(CatalogSkill {
                    id: s.id,
                    name: s.name,
                    group_id: s.group,
                    rarity: s.rarity,
                    rate: s.rate,
                    grade: s.grade,
                    cost: s.cost,
                    display_order: s.order,
                    category: s.category,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let events = rows(files, "events.json", &mut client, |row: &CatalogEvent| {
            row.id
        })?;
        let mut catalog = GameCatalog::from_parts(events, skills);
        catalog.ext.skill_kinds = skill_kinds;
        let mut cards = CardDatabase::default();
        for row in rows(files, "cards.json", &mut client, |r: &Support| r.id)? {
            let id = row.id;
            let kind = row.kind as u32;
            if !(1..=3).contains(&row.rarity) {
                return Err(format!("invalid card rarity for {id}"));
            }
            if let Some(effects) = &row.effects {
                if effects.levels.iter().any(|level| !level.valid()) {
                    return Err(format!("invalid effect value for card {id}"));
                }
                if effects.unique.as_ref().is_some_and(|u| u.from > 4) {
                    return Err(format!("invalid unlock of the unique effect for card {id}"));
                }
                if effects.source.trim().is_empty() {
                    return Err(format!("missing effects source for card {id}"));
                }
                if let Some(skill) = effects
                    .hint_skills
                    .iter()
                    .find(|s| !catalog.skills.contains_key(s))
                {
                    return Err(format!("card {id}: undefined hint skill {skill}"));
                }
            }
            cards.insert_catalog_card(
                i32::try_from(id).map_err(|_| format!("invalid card ID {id}"))?,
                kind as i32,
                row.effects,
            );
            catalog.ext.supports.insert(
                id,
                Identity {
                    id,
                    name: row.name,
                    chara: row.chara,
                    chara_id: row.chara_id,
                    nickname: row.nickname,
                }
                .catalog(Some(kind), Some(row.rarity))?,
            );
        }
        for row in rows(files, "trainees.json", &mut client, |r: &Trainee| r.id)? {
            let id = row.id;
            let goals = row.goals()?;
            if !row.growth.iter().all(|g| (0..=100).contains(g)) {
                return Err(format!("invalid growth for trainee {id}"));
            }
            catalog.ext.trainees.insert(
                id,
                Identity {
                    id,
                    name: row.name,
                    chara: row.chara,
                    chara_id: row.chara_id,
                    nickname: row.nickname,
                }
                .catalog(None, None)?,
            );
            catalog.ext.trainee_data.insert(
                id,
                TraineeData {
                    five_status_bonus: row.growth,
                    goals,
                },
            );
        }
        for row in rows(files, "races.json", &mut client, |r: &Race| r.id)? {
            if row.name.trim().is_empty()
                || row.track.trim().is_empty()
                || row.distance == 0
                || !matches!(row.grade.as_str(), "GⅠ" | "GⅡ" | "GⅢ" | "OP" | "Pre-OP")
                || !matches!(row.surface.as_str(), "草地" | "泥地")
                || !matches!(
                    row.distance_type.as_str(),
                    "短距离" | "英里" | "中距离" | "长距离"
                )
            {
                return Err(format!("invalid race {}", row.id));
            }
            let turns = turns(row.id, &row.turns)?;
            catalog.ext.races.insert(
                row.id,
                CatalogRaceCourse {
                    id: row.id,
                    name: row.name,
                    grade: row.grade,
                    track: row.track,
                    surface: row.surface,
                    distance: row.distance,
                    distance_type: row.distance_type,
                    required_fans: row.fans,
                    win_fans: row.win_fans,
                    turns,
                },
            );
        }
        Ok(Self { cards, catalog })
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use crate as uma_brain;
    include!("../tests/fixtures/game_data.rs");
}
