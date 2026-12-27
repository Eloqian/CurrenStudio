//! The public data package is sufficient for UAF model inputs and searchable catalogs.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use uma_brain::game_data::{GameData, TABLES};

fn bundled() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data")
}
fn read_data(dir: &Path) -> Result<GameData, String> {
    let files = TABLES
        .into_iter()
        .map(|(_, name)| {
            Ok((
                name.to_owned(),
                fs::read(dir.join(name)).map_err(|e| e.to_string())?,
            ))
        })
        .collect::<Result<_, String>>()?;
    GameData::decode(&files)
}
fn load(name: &str) -> Value {
    serde_json::from_slice(&fs::read(bundled().join(name)).unwrap()).unwrap()
}

#[test]
fn game_data_loads_the_published_cn_tables_and_distinguishes_missing_effects() {
    let data = read_data(&bundled()).unwrap();
    let cards = load("cards.json");
    let rows = cards["entries"].as_array().unwrap();
    for row in rows {
        let id = row["id"].as_i64().unwrap() as i32;
        assert!(data.catalog.support_card_by_id(id as u32).is_some());
        for lb in 0..5 {
            let level = &row["effects"]["levels"][lb];
            let got = data.cards.uaf_card_features(id, lb as u8, &[Some(0); 6]);
            assert_eq!(got.is_some(), !level.is_null(), "{id} LB {lb}");
            if let Some((_, race_bonus)) = got {
                assert_eq!(race_bonus, level["race_bonus"].as_f64().unwrap() as f32);
            }
        }
    }
    let trainee = &load("trainees.json")["entries"][0];
    let id = trainee["id"].as_u64().unwrap() as u32;
    let turns: Vec<_> = trainee["race_turns"]
        .as_array()
        .unwrap()
        .iter()
        .zip(trainee["race_ids"].as_array().unwrap())
        .map(|(v, id)| (v.as_u64().unwrap() as u8 - 1, Some(id.as_u64().unwrap() as u32).filter(|id| *id != 0)))
        .collect();
    assert_eq!(
        data.catalog.trainee_goals(id).unwrap().races,
        turns
    );
    let race = &load("races.json")["entries"][0];
    let entry = data
        .catalog
        .race_by_id(race["id"].as_u64().unwrap() as u32)
        .unwrap();
    assert_eq!(
        entry.turns[0] + 1,
        race["turns"][0].as_u64().unwrap() as u16
    );
    assert_eq!(
        data.catalog.events_len(),
        load("events.json")["entries"].as_array().unwrap().len()
    );
    assert_eq!(
        data.catalog.skills_len(),
        load("skills.json")["entries"].as_array().unwrap().len()
    );
}

struct Local(PathBuf);
impl Local {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "curren-game-data-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        for (_, name) in TABLES {
            fs::copy(bundled().join(name), root.join(name)).unwrap();
        }
        Self(root)
    }
    fn cards(&self, f: impl FnOnce(&mut Value)) {
        let mut cards = load("cards.json");
        f(&mut cards);
        fs::write(
            self.0.join("cards.json"),
            serde_json::to_vec(&cards).unwrap(),
        )
        .unwrap();
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn game_data_partial_coverage_preserves_break_and_reports_an_invalid_effect() {
    let local = Local::new();
    let cards = load("cards.json");
    let index = cards["entries"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| !c["effects"].is_null())
        .unwrap();
    let id = cards["entries"][index]["id"].as_u64().unwrap() as i32;
    local.cards(|v| v["entries"][index]["effects"]["levels"][2] = Value::Null);
    assert!(read_data(&local.0).err().unwrap().contains("cards.json"));
    local.cards(|v| {
        v["entries"][index]["effects"]["levels"][2]
            .as_object_mut()
            .unwrap()
            .remove("training");
    });
    assert!(read_data(&local.0).err().unwrap().contains("training"));
    local.cards(|v| v["entries"][index]["effects"]["source"] = json!(" "));
    assert!(read_data(&local.0).err().unwrap().contains(&id.to_string()));
    local.cards(|v| {
        v["entries"][1]["id"] = v["entries"][0]["id"].clone();
    });
    assert!(read_data(&local.0).err().unwrap().contains("unique"));
    local.cards(|v| v["client"] = json!("different"));
    assert!(read_data(&local.0).err().unwrap().contains("version"));
}

#[test]
fn game_data_hint_weights_are_independent_of_card_bonus_and_uncovered_cards() {
    let data = read_data(&bundled()).unwrap();
    let rows = load("cards.json");
    let row = rows["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["type"] == "speed"
                && r["effects"]["hint_skills"]
                    .as_array()
                    .is_some_and(|h| !h.is_empty())
        })
        .unwrap();
    let id = row["id"].as_i64().unwrap() as i32;
    let skill = row["effects"]["hint_skills"][0].as_u64().unwrap() as u32;
    let mut prefs = uma_core::SkillPrefConfig::default();
    prefs.must_buy_skill_ids.clear();
    prefs.banned_skill_ids.clear();
    prefs.skill_priorities.clear();
    assert_eq!(
        data.cards.uaf_hint_target(id, &prefs, Some(&data.catalog)),
        Some(0.)
    );
    for (priority, weight) in [(1, 0.5), (2, 0.75), (3, 1.)] {
        prefs.skill_priorities.insert(skill, priority);
        assert_eq!(
            data.cards.uaf_hint_target(id, &prefs, Some(&data.catalog)),
            Some(weight)
        );
    }
    prefs.must_buy_skill_ids.push(skill);
    prefs.skill_priorities.clear();
    assert_eq!(
        data.cards.uaf_hint_target(id, &prefs, Some(&data.catalog)),
        Some(1.)
    );
    prefs.banned_skill_ids.push(skill);
    assert_eq!(
        data.cards.uaf_hint_target(id, &prefs, Some(&data.catalog)),
        Some(0.)
    );
}

#[test]
fn scheduled_target_uses_exactly_one_conversion_from_the_published_day() {
    let data = read_data(&bundled()).unwrap();
    let mut races = uma_core::RaceScheduleConfig::default();
    for (turn, id) in [(22, 1022), (47, 1023), (59, 1012), (21, 1022)] {
        races.target_races_by_turn.insert(turn, id);
    }
    for (turn, id) in [(22, 1022), (47, 1023), (59, 1012)] {
        assert_eq!(
            uma_brain::race_planner::scheduled_target(&races, &data.catalog, turn),
            Some(id)
        );
    }
    assert_eq!(
        uma_brain::race_planner::scheduled_target(&races, &data.catalog, 21),
        None
    );
}

#[test]
fn unknown_fields_are_rejected_in_cards_trainees_choices_and_failure() {
    for (name, nested) in [
        ("cards.json", ""),
        ("trainees.json", ""),
        ("events.json", "choice"),
        ("events.json", "failure"),
    ] {
        let local = Local::new();
        let mut doc = load(name);
        let target = match nested {
            "choice" => &mut doc["entries"][0]["choices"][0][0],
            "failure" => {
                let choice = &mut doc["entries"][0]["choices"][0][0];
                choice["failure"] = json!({});
                &mut choice["failure"]
            }
            _ => &mut doc["entries"][0],
        };
        target["effect_text"] = json!("unexpected");
        fs::write(local.0.join(name), serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(read_data(&local.0).err().unwrap().contains("unknown field"));
    }
}
