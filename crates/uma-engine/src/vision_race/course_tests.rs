//! Compare the two pages against the shipped calendar, including clashes of two races.
use super::*;
use crate::runtime_tests::{game_data_files, proposal};
use uma_core::StateSource;

fn entered(turn: u16, id: u32, name: &str, venue: Option<&str>, surface: &str, distance: u32) -> EnteredRace {
    let mut game = crate::StateCommitter::new("race", StateSource::Vision).commit(proposal("fall")).unwrap();
    game.turn = turn;
    EnteredRace {
        scope: RaceScope::from(&game), race_id: id, grade: None, title: name.into(),
        course: Some((venue.map(str::to_owned), surface.into(), distance)), mandatory: false,
    }
}

fn dialog(title: &str, venue: Option<&str>, surface: &str, distance: u32) -> RaceConfirmModal {
    RaceConfirmModal {
        kind: RaceConfirmKind::Registration, premium_currency: false, displayed_title: Some(title.into()),
        course: Some((venue.map(str::to_owned), surface.into(), distance)), streak: None,
        proceed: Some((42, 43)), cancel: None,
    }
}

#[test]
fn an_obscured_venue_needs_a_unique_dialog_course_on_the_dispatched_day() {
    let db = uma_brain::game_data::GameData::decode(&game_data_files()).unwrap().catalog;
    let check = |turn, id, row, venue, metres, title: &str| {
        let r = db.race_by_id(id).unwrap();
        let entry = entered(turn, id, &r.name, row, &r.surface, r.distance);
        entry.matches_dialog(&dialog(title, venue, "草地", metres), Some(&db))
    };
    let (k, t) = (Some("京都"), Some("东京"));
    assert!(check(69, 1017, None, k, 2200, "伊丽莎白女王杯e"));
    assert!(check(69, 1017, k, None, 2200, "伊丽莎白女王杯e"));
    assert!(!check(69, 1017, None, None, 2200, "?"));
    assert!(!check(69, 1017, None, k, 2200, "宝冢纪念"));
    assert!(!check(69, 1017, k, k, 2000, "伊丽莎白女王杯"));
    assert!(!check(69, 1017, None, t, 2200, "?"));
    assert!(!check(70, 1018, k, None, 1600, "?"));
    assert!(check(70, 1018, None, k, 1600, "?"));
    assert!(!check(34, 1010, t, t, 2400, "奥克斯"));
    assert!(!check(34, 1010, t, t, 2400, "?"));
    assert!(check(34, 1010, t, t, 2400, "全国德比"));
    assert!(check(34, 1010, t, t, 2400, "东京优骄"));
    assert!(!check(34, 1010, t, t, 2400, "东京奥克斯"));
    assert!(!check(34, 1009, t, t, 2400, "东京优骄"));
    assert!(check(69, 1017, k, Some("都"), 2200, "伊丽莎白女王杯"));
    assert!(!check(69, 1017, k, t, 2200, "伊丽莎白女王杯"));
    assert!(!check(70, 1018, k, Some("都"), 1600, "?"));

    let maiden = entered(22, 900_022, "初级零胜战", Some("函馆"), "草地", 1800);
    let matches = |name, track| maiden.matches_dialog(&dialog(name, Some(track), "草地", 1800), Some(&db));
    assert!(matches("初级零胜战", "馆"));
    assert!(matches("初级零腔战", "函馆"));
    assert!(!matches("初级零胜战", "东京"));
    assert!(!matches("初级零腔战", "馆"));
}

#[test]
fn a_shared_course_requires_title_evidence_for_the_intended_race() {
    let db = uma_brain::game_data::GameData::decode(&game_data_files()).unwrap().catalog;
    for race in db.all_races() {
        for &day in &race.turns {
            let venue = Some(race.track.trim_end_matches("赛场"));
            let entry = entered(day + 1, race.id, &race.name, venue, &race.surface, race.distance);
            let confirm = |title: &str| entry.matches_dialog(
                &dialog(title, venue, &race.surface, race.distance), Some(&db),
            );
            assert!(confirm(&race.name));
            assert!(confirm(&format!("{}e", race.name)), "{}", race.name);
            for other in db.all_races().filter(|r| r.id != race.id && r.turns.contains(&day)
                && r.track == race.track && r.surface == race.surface && r.distance == race.distance)
            {
                assert!(!confirm("?"), "{}", race.name);
                assert!(!confirm(&other.name));
                assert!(!confirm(&format!("{}e", other.name)), "{}", other.name);
            }
        }
    }
}
