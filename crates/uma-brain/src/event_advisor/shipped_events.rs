//! What the bundled event data says, and which answer it leads to.
use super::*;
use crate::game_data::fixture::packaged_catalog;
use uma_core::ScenarioKind;

fn answer(id: u32, turn: u16, vital: u16, mood: u8) -> Option<i64> {
    let cat = packaged_catalog();
    let query = EventQuery {
        event_id: Some(id),
        available_choices: (0..cat.event_by_id(id).unwrap().choices.len() as i64).collect(),
        scenario: Some(ScenarioKind::Uaf),
        turn: Some(turn),
        vital: Some(vital),
        max_vital: Some(100),
        mood: Some(mood),
        is_breeder: true,
        ..Default::default()
    };
    EventAdvisor::advise(cat, &query, &EventChoiceConfig::default()).select_index
}

fn row(id: u32, answer: usize) -> &'static CatalogEventChoice {
    &packaged_catalog().event_by_id(id).unwrap().choices[answer - 1][0]
}

#[test]
fn an_answer_that_ends_the_outings_loses_even_at_full_energy_and_best_mood() {
    for id in [809_005_004, 809_008_004, 809_043_004, 809_044_004] {
        for turn in [5, 20, 40] {
            let chosen = row(id, answer(id, turn, 100, 5).unwrap() as usize + 1);
            assert!(chosen.opens_outings && chosen.failure.as_ref().is_none_or(|f| f.opens_outings), "{id} on turn {turn}");
        }
    }
    let outings = [
        (809_001_004, vec![1]), (809_002_004, vec![1, 2]), (809_004_004, vec![1]),
        (809_005_004, vec![1, 2]), (809_006_004, vec![1, 2]), (809_008_004, vec![1]),
        (809_043_004, vec![1, 2]), (809_044_004, vec![1]),
    ];
    for (id, opening) in outings {
        for n in 1..=packaged_catalog().event_by_id(id).unwrap().choices.len() {
            assert_eq!(row(id, n).opens_outings, opening.contains(&n), "{id} answer {n}");
            assert_eq!(row(id, n).ends_chain, !opening.contains(&n), "{id} answer {n}");
        }
    }
    // The meal with 佐岳鸣 can go wrong and end her story. 安心泽刺刺美 comes along either way.
    let failure = |id, n| row(id, n).failure.as_ref().unwrap();
    assert!(failure(809_043_004, 2).ends_chain && !failure(809_043_004, 2).opens_outings);
    assert!(failure(809_005_004, 1).opens_outings && failure(809_005_004, 2).opens_outings);
}

#[test]
fn an_answer_that_ends_a_card_story_loses_to_the_one_that_continues_it() {
    assert_eq!(answer(830_063_002, 40, 50, 3), Some(0));
    assert_eq!(answer(820_029_001, 40, 50, 3), Some(0));
    assert_eq!(answer(830_048_001, 40, 100, 5), Some(0));
    assert_eq!(answer(830_074_002, 40, 100, 5), Some(0));
    for (id, n) in [
        (820_023_001, 2), (820_029_001, 3), (830_007_002, 2), (830_048_001, 2), (830_058_002, 2),
        (830_063_002, 2), (830_074_002, 2), (830_169_001, 2), (830_174_002, 2),
    ] {
        assert!(row(id, n).ends_chain, "{id} answer {n}");
    }
    assert!(row(830_112_001, 1).failure.as_ref().unwrap().ends_chain);
}

/// A gold hint nobody asked for is no reason to end her story either.
#[test]
fn an_unasked_gold_hint_does_not_end_a_story() {
    for id in [830_174_002, 830_187_002] {
        assert!(row(id, 2).ends_chain && row(id, 2).has_skill_hint);
        for turn in [30, 70] {
            assert_eq!(answer(id, turn, 50, 3), Some(0), "{id} on turn {turn}");
        }
    }
}

/// Two levels of mood are only one when a single one is left.
#[test]
fn mood_counts_as_far_as_it_can_still_rise() {
    assert_eq!((row(830_098_002, 1).energy_delta, row(830_098_002, 2).mood_delta), (25, 2));
    assert_eq!([3, 4, 5].map(|mood| answer(830_098_002, 30, 50, mood)), [Some(1), Some(0), Some(0)]);
}

#[test]
fn a_higher_maximum_is_no_recovery_and_counts_by_the_turns_left() {
    // +4 to the maximum was once taken for +4 energy, worth 16 points here.
    assert_eq!(answer(801_078_001, 30, 50, 3), Some(0));
    assert_eq!(answer(830_057_001, 30, 50, 3), Some(1));
    assert_eq!(answer(830_083_001, 30, 100, 5), Some(0));
    assert_eq!((row(801_078_001, 2).energy_delta, row(801_078_001, 2).max_energy_delta), (0, 4));
    assert_eq!((row(809_005_000, 3).energy_delta, row(809_005_000, 3).max_energy_delta), (40, 12));
    assert_eq!((row(801_053_001, 2).energy_delta, row(801_053_001, 2).max_energy_delta), (-5, 4));

    let raised: CatalogEventChoice =
        serde_json::from_value(serde_json::json!({"option": "a", "max_energy_delta": 4})).unwrap();
    let points = |turn, vital| {
        let query = EventQuery { scenario: Some(ScenarioKind::Uaf), turn, vital, max_vital: Some(100), ..Default::default() };
        score(&raised, packaged_catalog(), true, &query, false).1
    };
    assert_eq!(points(Some(6), Some(100)), points(Some(6), Some(20)));
    assert!(points(Some(6), None) > points(Some(48), None) && points(Some(48), None) > 0);
    assert_eq!(points(Some(78), None), 0);
    assert!(points(None, None) > 0);
    // A scenario without a known length has no turns left to count.
    let elsewhere = EventQuery { scenario: Some(ScenarioKind::Unsupported), ..Default::default() };
    assert_eq!(score(&raised, packaged_catalog(), true, &elsewhere, false).1, 0);
}

#[test]
fn a_story_counts_in_full_until_the_last_year_and_then_by_the_turns_left() {
    let points = |flag: &str, turn| {
        let choice: CatalogEventChoice = serde_json::from_value(serde_json::json!({"option": "a", flag: true})).unwrap();
        let query = EventQuery { scenario: Some(ScenarioKind::Uaf), turn, ..Default::default() };
        score(&choice, packaged_catalog(), true, &query, false).1
    };
    for (turn, worth) in [(None, 90), (Some(1), 90), (Some(54), 90), (Some(66), 45), (Some(74), 15), (Some(78), 0)] {
        assert_eq!((points("opens_outings", turn), points("ends_chain", turn)), (100 * worth, -100 * worth), "{turn:?}");
    }
    // Near the end the reward in hand wins over outings and events that can hardly still come.
    for (id, vital, mood, early, late) in
        [(809_008_004, 100, 5, 0, 1), (809_043_004, 100, 5, 0, 2), (820_029_001, 50, 3, 0, 2)]
    {
        assert_eq!(answer(id, 54, vital, mood), Some(early), "{id}");
        assert_eq!(answer(id, 74, vital, mood), Some(late), "{id}");
    }
}

#[test]
fn answers_that_had_no_recorded_effect_are_weighed_by_it() {
    for turn in [30, 50] {
        assert_eq!(answer(820_060_002, turn, 50, 3), Some(1), "turn {turn}");
    }
    assert_eq!(answer(801_103_002, 30, 100, 3), Some(0));
    assert_eq!(answer(830_189_002, 30, 50, 3), Some(1));
    assert_eq!(answer(830_174_002, 30, 50, 3), Some(0));
    for id in [501_073_102, 501_076_102, 501_078_102, 501_083_102, 501_087_102, 501_115_102, 501_131_102] {
        assert_eq!(answer(id, 49, 100, 3), Some(1), "{id}");
        assert_eq!(answer(id, 49, 50, 3), Some(0), "{id}");
        assert_eq!((row(id, 1).energy_delta, row(id, 2).stats, row(id, 3).skill_pt), (30, [8; 5], 35));
    }
}

#[test]
fn every_state_is_named_and_a_chance_is_marked() {
    let known = |id: u8| matches!(id, 1..=32 | 100..=103);
    for event in packaged_catalog().events.values() {
        for choice in event.choices.iter().flatten() {
            for out in std::iter::once(choice.success_outcome()).chain(choice.failure.as_deref().cloned()) {
                assert!(out.conditions.iter().copied().all(known), "{}", event.id);
                assert!(!out.conditions_by_chance || !out.conditions.is_empty(), "{}", event.id);
                // 闪耀计划 restricts the next training, which is no condition of the client.
                if event.id != 501_037_524 {
                    assert_eq!(out.has_good_buff || out.has_bad_buff, !out.conditions.is_empty(), "{}", event.id);
                }
            }
        }
    }
    let states = |id, n| (row(id, n).conditions.clone(), row(id, n).conditions_by_chance);
    assert_eq!(states(501_001_713, 2), (vec![10], false));
    assert_eq!(states(501_001_714, 2), (vec![10], true));
    assert_eq!(states(501_001_805, 1), (vec![7], true));
    assert_eq!(states(801_065_001, 2), (vec![9], false));
    assert_eq!(states(501_023_515, 2), (vec![10, 9], true));
    assert_eq!(states(809_043_004, 1), (vec![26], false));
}

#[test]
fn taught_skills_are_no_hints() {
    let cat = packaged_catalog();
    for id in [501_001_720, 501_073_720, 809_005_000] {
        assert_eq!(row(id, 2).learned_skills, ["直线恢复", "弯道恢复○"]);
        assert!(!row(id, 2).has_skill_hint && row(id, 2).skill_names.is_empty());
    }
    assert_eq!(row(809_005_004, 3).learned_skills, ["竹篮打水"]);
    let failure = row(809_005_004, 1).failure.as_ref().unwrap();
    assert_eq!(failure.learned_skills, ["弯道恢复×"]);
    assert!(!failure.has_bad_buff);
    for event in cat.events.values() {
        for choice in event.choices.iter().flatten() {
            let failed = choice.failure.iter().flat_map(|f| &f.learned_skills);
            for name in choice.learned_skills.iter().chain(failed) {
                assert_eq!(cat.skills.values().filter(|s| s.name == *name).count(), 1, "{name}");
            }
        }
    }

    let points = |value: serde_json::Value| {
        let choice: CatalogEventChoice = serde_json::from_value(value).unwrap();
        score(&choice, cat, true, &EventQuery::default(), false)
    };
    let nothing = points(serde_json::json!({"option": "a"}));
    let hint = points(serde_json::json!({"option": "a", "has_skill_hint": true, "hint_lv": 1, "skill_names": ["直线恢复"]}));
    let taught = points(serde_json::json!({"option": "a", "learned_skills": ["直线恢复"]}));
    let harmful = points(serde_json::json!({"option": "a", "learned_skills": ["弯道恢复×"]}));
    assert!(harmful < nothing && nothing < hint && hint < taught);
    // Like a bad condition, it is no answer without a loss.
    assert!(nothing.0 && !harmful.0);
}

/// Every career meets these. They had no effects on record.
#[test]
fn results_of_races_and_random_stats_are_told_in_words() {
    for (id, energy) in [(501_016_708, "体力 -15"), (501_016_709, "体力 -20"), (501_016_710, "体力 -25")] {
        assert_eq!(row(id, 1).notes[0], energy);
        assert_eq!((row(id, 1).notes.len(), row(id, 2).notes.len()), (5, 5), "{id}");
        assert_eq!(answer(id, 40, 50, 3), Some(0), "{id}");
    }
    let mut empty = 0;
    for event in packaged_catalog().events.values() {
        for choice in event.choices.iter().flatten() {
            empty += usize::from(choice.failure.is_none() && choice.success_outcome() == CatalogEventOutcome::default());
            for out in std::iter::once(choice.success_outcome()).chain(choice.failure.as_deref().cloned()) {
                let told = i64::from(out.stats.iter().sum::<i32>()) == out.stats_sum;
                assert!(told || !out.notes.is_empty(), "{} hides which stats change", event.id);
            }
        }
    }
    assert!(empty <= 60, "{empty} answers without an effect");
    // As the window of the game shows them. The wiki has older numbers for the CN client.
    assert_eq!((row(501_016_101, 1).stats, row(501_016_102, 2).stats), ([0, 0, 25, 0, 0], [8; 5]));
}
