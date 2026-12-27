use super::*;
use crate::game_data::fixture::packaged_catalog;

fn race(id: u32, grade: &str, day: u16, required_fans: u32, win_fans: u32) -> CatalogRaceCourse {
    CatalogRaceCourse { id, grade: grade.into(), turns: vec![day], required_fans, win_fans, ..Default::default() }
}

fn catalog(races: Vec<CatalogRaceCourse>) -> GameCatalog {
    let mut db = GameCatalog::default();
    db.set_races_for_test(races);
    db
}

const FITS: &dyn Fn(&CatalogRaceCourse) -> bool = &|_| true;

fn exact(fans: u32) -> Option<Fans> {
    Some(Fans { at_least: fans, exact: true })
}

#[test]
fn the_story_keeps_one_day_of_a_branch_until_the_career_shows_which() {
    let goals = CareerGoals {
        races: vec![(30, Some(1)), (53, None)],
        branches: vec![vec![(32, Some(2)), (33, Some(3))], vec![(43, Some(4)), (45, Some(5))]],
        ..Default::default()
    };
    let story = |today, seen: &[(u8, bool)]| {
        goals.story(today, |day| seen.iter().find(|(d, _)| *d == day).map(|(_, raced)| *raced))
            .iter().map(|(day, _)| *day).collect::<Vec<_>>()
    };
    assert_eq!(story(20, &[]), [30, 53, 32, 43]);
    // The page of day 32 shows an ordinary turn, so the other day has to be the one.
    assert_eq!(story(32, &[(30, true), (32, false)]), [30, 53, 33, 43]);
    assert_eq!(story(32, &[(30, true), (32, true)]), [30, 53, 32, 43]);
    assert_eq!(story(44, &[(30, true), (32, true), (43, true)]), [30, 53, 32, 43]);
    // Nobody saw day 32, and it may have been the race.
    assert_eq!(story(33, &[(30, true)]), [30, 53, 43]);
    // Even a certain date gives way to what the page shows.
    assert_eq!(story(30, &[(30, false)]), [53, 32, 43]);
}

#[test]
fn missing_fans_start_racing_as_soon_as_the_later_days_have_no_race_to_spare() {
    let db = catalog((20..26).map(|day| race(u32::from(day), "GⅢ", day, 0, 1000)).collect());
    let mut cfg = RaceScheduleConfig::default();
    let due = |cfg: &RaceScheduleConfig, today, missing, suits| {
        RaceOutlook { catalog: &db, cfg, today, fans: exact(700), suits }.fans_due(26, missing)
    };
    // Five races follow day 20 and four of them have to be enough.
    assert_eq!(due(&cfg, 20, 4000, FITS), Some(false));
    assert_eq!(due(&cfg, 20, 4001, FITS), Some(true));
    assert_eq!(due(&cfg, 24, 1, FITS), Some(true), "one race left is none to spare");
    // Where she does not fit she only starts when nothing else can reach the number.
    let from_23: &dyn Fn(&CatalogRaceCourse) -> bool = &|race| race.id >= 23;
    assert_eq!(due(&cfg, 20, 3000, from_23), Some(false));
    assert_eq!(due(&cfg, 20, 3001, from_23), Some(true));

    // A planned race brings what it brings, not what the best race of its day would.
    let db = catalog(vec![race(1, "GⅢ", 20, 0, 1000), race(2, "GⅠ", 21, 0, 9000), race(3, "OP", 21, 0, 500), race(4, "GⅢ", 22, 0, 1000)]);
    let due = |cfg: &RaceScheduleConfig| RaceOutlook { catalog: &db, cfg, today: 20, fans: exact(700), suits: FITS }.fans_due(26, 900);
    assert_eq!(due(&cfg), Some(false));
    cfg.target_races_by_turn.insert(21, 3);
    assert_eq!(due(&cfg), Some(true));
}

#[test]
fn only_races_open_at_the_fans_reached_by_then_count() {
    let db = catalog(vec![
        race(1, "OP", 20, 0, 1000), race(2, "GⅠ", 21, 1500, 9000), race(3, "OP", 22, 0, 1000), race(4, "GⅠ", 23, 1500, 9000),
    ]);
    let due = |fans| RaceOutlook { catalog: &db, cfg: &Default::default(), today: 20, fans: exact(fans), suits: FITS }.fans_due(24, 2000);
    assert_eq!(due(1500), Some(false));
    assert_eq!(due(700), Some(true), "without a win on day 22 the race of day 23 stays closed");
}

const PLACES: PlaceGoal = PlaceGoal { from: 21, deadline: 27, grade: RaceGrade::G3, rank: 3, count: 2 };

#[test]
fn places_start_when_the_later_days_only_just_cover_them() {
    let mut races: Vec<_> = (20..=26).map(|day| race(u32::from(day), "GⅢ", day, 0, 1000)).collect();
    races.push(race(40, "OP", 20, 0, 9000));
    let db = catalog(races);
    let mut cfg = RaceScheduleConfig::default();
    let due = |cfg: &RaceScheduleConfig, today, missing, suits| {
        RaceOutlook { catalog: &db, cfg, today, fans: exact(700), suits }.places_due(&PLACES, missing)
    };
    // Days 21 to 25 are sure. The last turn, day 26, is not counted on.
    assert_eq!(due(&cfg, 20, 4, FITS), None);
    assert_eq!(due(&cfg, 20, 5, FITS), Some(GoalRace::Places));
    assert_eq!(due(&cfg, 22, 2, FITS), None);
    assert_eq!(due(&cfg, 23, 2, FITS), Some(GoalRace::Places));
    assert_eq!(due(&cfg, 26, 1, FITS), Some(GoalRace::Places), "it is still tried on the last turn");
    // She waits for the days that suit her, unless there are too few of them.
    let from_23: &dyn Fn(&CatalogRaceCourse) -> bool = &|race| race.id >= 23;
    assert_eq!(due(&cfg, 21, 3, from_23), None);
    assert_eq!(due(&cfg, 21, 4, from_23), Some(GoalRace::Places));
    // A race the player planned keeps its day, also when it does not count.
    cfg.target_races_by_turn.insert(20, 40);
    assert_eq!(due(&cfg, 20, 5, FITS), None);
}

#[test]
fn an_entry_that_needs_more_fans_is_prepared_in_time() {
    let db = catalog(vec![
        race(1, "OP", 20, 350, 1000), race(2, "OP", 21, 350, 1000), race(3, "OP", 22, 350, 1000), race(4, "GⅢ", 25, 1000, 9000),
    ]);
    let due = |today, fans| RaceOutlook { catalog: &db, cfg: &Default::default(), today, fans, suits: FITS }.places_due(&PLACES, 1);
    assert_eq!(due(20, exact(700)), None);
    assert_eq!(due(21, exact(700)), Some(GoalRace::Fans));
    assert_eq!(due(21, exact(1000)), None);
    assert_eq!(due(21, None), None, "unknown fans are no reason to collect some");
    assert_eq!(due(25, None), Some(GoalRace::Places), "the list shows whether the race is open");
}

/// Every placing goal of the client is met on the calendar of the client, before its last turn and
/// although the first race is lost.
#[test]
fn every_placing_goal_of_the_client_is_met_with_one_lost_race() {
    let db = packaged_catalog();
    let mut seen = Vec::new();
    for id in db.ext.trainees.keys() {
        for goal in &db.trainee_goals(*id).unwrap().places {
            let (mut fans, mut missing, mut lost) = (FIRST_WIN_FANS + 200, goal.count, false);
            if goal.from > 24 {
                fans = 25_000;
            }
            for turn in goal.from..=goal.deadline {
                if missing == 0 {
                    break;
                }
                let outlook = RaceOutlook { catalog: db, cfg: &Default::default(), today: turn - 1, fans: exact(fans), suits: FITS };
                let Some(what) = outlook.places_due(goal, missing) else { continue };
                assert!(turn < goal.deadline || goal.deadline == 24, "{id}: nothing is left for the last turn");
                fans += outlook.today().map(|race| race.win_fans).max().unwrap();
                if what == GoalRace::Places {
                    if lost { missing -= 1 } else { lost = true }
                }
            }
            assert_eq!(missing, 0, "{id} {goal:?}");
            seen.push((id / 100, goal.deadline, goal.count));
        }
    }
    seen.dedup();
    assert_eq!(seen, [
        (1006, 60, 2), (1019, 60, 3), (1021, 49, 4), (1046, 25, 2), (1062, 24, 1),
        (1066, 57, 3), (1076, 32, 1), (1076, 46, 1), (1089, 47, 3),
    ]);
}

/// 重炮 needs 10,000 fans by turn 37 and has 700 after the debut. With the old three turns before
/// the deadline she could not get there.
#[test]
fn a_large_fan_goal_begins_long_before_its_last_three_turns() {
    let db = packaged_catalog();
    let goals = db.trainee_goals(102401).unwrap();
    assert_eq!((goals.fans.as_slice(), goals.next_fans(12, db)), (&[(36, 10_000)][..], Some(10_000)));
    let first = (13..36).find(|&today| {
        RaceOutlook { catalog: db, cfg: &Default::default(), today, fans: exact(700), suits: &|race| race.distance > 1800 && race.surface == "草地" }
            .fans_due(36, 9300) == Some(true)
    });
    assert!(first.is_some_and(|day| day + 1 < 34), "{first:?}");
}
