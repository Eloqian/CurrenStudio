//! The race calendar of the model: what the shipped data says and what the page overrules.
use super::*;
use crate::vision_uaf_state::{UafRaceResult, VisionUafHistory};
use uma_vision::ObservedRaceGrade::PreOp;

fn shipped() -> GameCatalog {
    uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog
}

fn calendar(schedule: &UafRaceSchedule) -> [String; 4] {
    [schedule.slot_type, schedule.grade, schedule.distance_type, schedule.surface]
        .map(|row| row.iter().map(|&code| char::from(b'0' + code)).collect())
}

/// R8.3 was trained on a calendar with the 26 Pre-OP races as GⅡ. The strings were written by the
/// program before their grade was corrected.
#[test]
fn the_calendar_input_of_the_model_stayed_what_it_was_trained_on() {
    let mut files = crate::runtime_tests::game_data_files();
    let db = uma_brain::game_data::GameData::decode(&files).unwrap().catalog;
    assert_eq!(calendar(&build_uaf_race_schedule(&Default::default(), Some(&db), &[])), [
        "000000000001033333333333333333333333333333333333333333333333333333333333010101",
        "000000000004034322222211343422121111133221111111221121211211333221111111010101",
        "000000000000011222111223232232232323323311233224323231242423123311233224000000",
        "000000000000011111121211111211111111211111211121122211111111111111211121000000",
    ]);

    let mut races: serde_json::Value = serde_json::from_slice(&files["races.json"]).unwrap();
    let rows = races["entries"].as_array_mut().unwrap();
    let mut corrected = Vec::new();
    for row in rows.iter_mut().filter(|row| row["grade"] == "Pre-OP") {
        row["grade"] = "GⅡ".into();
        corrected.push((row["turns"][0].as_u64().unwrap() as u16 - 1, row["id"].as_u64().unwrap() as u32));
    }
    assert_eq!(corrected.len(), 26);
    let mut maiden = rows[0].clone();
    for (key, value) in [("id", 9312.into()), ("grade", "GⅢ".into()), ("turns", serde_json::json!([41, 65])), ("distance", 1400.into())] {
        maiden[key] = value;
    }
    rows.push(maiden);
    files.insert("races.json".into(), serde_json::to_vec(&races).unwrap());
    let trained = uma_brain::game_data::GameData::decode(&files).unwrap().catalog;

    // One plan for every corrected race, and none.
    let plans = corrected.iter().map(|&entry| [entry].into()).chain([Default::default()]);
    let plans: Vec<_> = plans.map(|target_races_by_turn| RaceScheduleConfig { target_races_by_turn, ..Default::default() }).collect();
    let trainees = db.search_trainees("", usize::MAX);
    assert_eq!(trainees.len(), 178);
    for trainee in trainees {
        let goals = db.trainee_goals(trainee.id).unwrap();
        for turn in [1, 34, 60] {
            let story = VisionUafHistory::default().story(goals, turn, None);
            for plan in &plans {
                let [new, old] = [&db, &trained].map(|db| build_uaf_race_schedule(plan, Some(db), &story));
                assert_eq!(new, old, "{} {plan:?}", trainee.id);
            }
        }
    }
}

#[test]
fn a_won_pre_op_race_is_known_and_is_no_graded_win() {
    let db = shipped();
    let schedule = build_uaf_race_schedule(&Default::default(), Some(&db), &[]);
    for printed in [Some(PreOp), None] {
        let mut history = VisionUafHistory { non_race_turns: !(1 << 17), ..Default::default() };
        history.record_race(UafRaceResult { turn: 18, entry: Some((4502, printed)), rank: 1 });
        let mut input = UafTurnInput { turn: 19, ..Default::default() };
        history.project_races(&mut input, &schedule, &Default::default(), Some(&db));
        assert_eq!((input.g2g3_wins, input.affinity_score, input.consecutive_race_turns), (0, 0., 1));
        assert_eq!(history.fans_won(&db), 1000);
    }
}

#[test]
fn a_story_day_the_page_shows_as_ordinary_can_be_trained() {
    // 富士奇石 runs either on turn 33 or on turn 34, and on turn 44 or 46.
    let db = shipped();
    let mut tr = tracker();
    tr.uma_id = Some(100501);
    tr.uaf.history.non_race_turns = (0..32).filter(|day| ![11, 22, 28, 30].contains(day)).map(|day| 1 << day).sum();
    let mut read = |turn: u16, mandatory: Option<bool>| {
        let bundle = tr.bundle.as_mut().unwrap();
        (bundle.turn, bundle.mandatory_race) = (turn, mandatory);
        let input = tr.assemble_uaf_input(&Default::default(), Some(&db), None, Default::default()).unwrap().0;
        let racing: Vec<_> = (0..72).filter(|&day| input.is_racing_turn[day]).map(|day| day + 1).collect();
        (racing, input.consecutive_race_turns, input.schedule.unwrap().slot_type[usize::from(turn) - 1])
    };
    assert_eq!(read(33, None).0, [12, 23, 29, 31, 33, 44, 54, 59, 68, 72]);
    assert_eq!(read(33, Some(false)), (vec![12, 23, 29, 31, 34, 44, 54, 59, 68, 72], 0, 3));
    assert_eq!(read(33, Some(true)), (vec![12, 23, 29, 31, 33, 44, 54, 59, 68, 72], 0, 1));
    // Turn 33 was trained, so it is no race on the way to turn 35.
    tr.uaf.history.non_race_turns |= 1 << 32;
    let bundle = tr.bundle.as_mut().unwrap();
    (bundle.turn, bundle.mandatory_race) = (34, Some(false));
    let input = tr.assemble_uaf_input(&Default::default(), Some(&db), None, Default::default()).unwrap().0;
    assert_eq!((input.consecutive_race_turns, input.is_racing_turn[32], input.is_racing_turn[33]), (0, false, false));
    let trains = uma_brain::legal_action_mask(&input);
    assert!(trains.into_iter().any(|legal| legal), "the page has five trainings");
}

#[test]
fn both_branches_of_yadan_race_on_turn_68() {
    let db = shipped();
    for id in [107101, 107102] {
        let goals = db.trainee_goals(id).unwrap();
        assert!(goals.races.contains(&(67, Some(1016))) && goals.branches.is_empty(), "{id}");
        let schedule = build_uaf_race_schedule(&Default::default(), Some(&db), &goals.races);
        assert_eq!((schedule.slot_type[67], schedule.grade[67], schedule.distance_type[67]), (1, 1, 3));
    }
}
