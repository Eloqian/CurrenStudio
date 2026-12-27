//! Complete the unmasked calendar and deck channels before releasing a turn to inference.

use crate::vision_career::VisionCareerTracker;
use uma_brain::{CardDatabase, GameCatalog, UafGuest, UafRaceSchedule, UafTurnInput};
use uma_core::{RaceScheduleConfig, ScenarioKind};

#[derive(Default)]
pub(crate) struct UafProfile<'a> {
    pub trainee_id: Option<u32>,
    pub goal: Option<&'a uma_core::SkillPrefConfig>,
}

use crate::vision_uaf_state::race_grade_code;

fn race_distance_code(dt: &str, meters: u32) -> u8 {
    let low = dt.trim().to_ascii_lowercase();
    if low.contains("短") || low.contains("sprint") || low.contains("short") {
        1
    } else if low.contains("英里") || low.contains("マイル") || low.contains("mile") {
        2
    } else if low.contains("中") || low.contains("medium") {
        3
    } else if low.contains("长") || low.contains("長") || low.contains("long") {
        4
    } else if meters == 0 {
        0
    } else if meters <= 1400 {
        1
    } else if meters <= 1800 {
        2
    } else if meters <= 2400 {
        3
    } else {
        4
    }
}

fn race_surface_code(surface: &str) -> u8 {
    let low = surface.trim().to_ascii_lowercase();
    if low.contains("草") || low.contains("芝") || low.contains("turf") {
        1
    } else if low.contains("泥") || low.contains("ダート") || low.contains("dirt") {
        2
    } else {
        0
    }
}

fn build_uaf_race_schedule(
    races: &RaceScheduleConfig,
    catalog: Option<&GameCatalog>,
    story: &[(u8, Option<u32>)],
) -> UafRaceSchedule {
    let mut sched = UafRaceSchedule::default();
    for &(idx, _) in story {
        sched.slot_type[usize::from(idx)] = 1;
    }
    for (idx, grade) in [(11, 4), (73, 1), (75, 1), (77, 1)] {
        sched.slot_type[idx] = 1;
        sched.grade[idx] = grade;
    }
    let Some(catalog) = catalog else { return sched };
    for course in catalog.all_races() {
        let grade = match uma_brain::race_planner::catalog_grade(&course.grade) {
            // R8.3 was trained on a calendar that held these races as GⅡ, and it has to see
            // the same one. Everywhere else they keep their own grade.
            Some(uma_brain::RaceGrade::PreOp) => 2,
            _ => race_grade_code(&course.grade),
        };
        if grade == 0 {
            continue;
        }
        for &t in &course.turns {
            if !uma_brain::scenario_allows_optional_race_0based(ScenarioKind::Uaf, t) {
                continue;
            }
            sched.enforce_catalog = true;
            let i = usize::from(t);
            // The story runs its own race that day, not the best one held.
            if story.iter().any(|&(day, race)| usize::from(day) == i && race.is_some_and(|id| id != course.id)) {
                continue;
            }
            let slot = if sched.slot_type[i] == 1 {
                1
            } else if races.requests_race_on(t, course.id) {
                2
            } else {
                3
            };
            if sched.slot_type[i] != 0
                && (slot > sched.slot_type[i]
                    || (slot == sched.slot_type[i]
                        && sched.grade[i] != 0
                        && grade >= sched.grade[i]))
            {
                continue;
            }
            sched.slot_type[i] = slot;
            sched.grade[i] = grade;
            sched.distance_type[i] = race_distance_code(&course.distance_type, course.distance);
            sched.surface[i] = race_surface_code(&course.surface);
        }
    }
    sched
}

/// Requests that `project_won_repeats` would withdraw after a win still to come.
fn repeat_races(races: &RaceScheduleConfig, schedule: &UafRaceSchedule, turn: u16) -> Vec<[u32; 3]> {
    if !races.skip_won_repeats {
        return Vec::new();
    }
    (turn.saturating_sub(1).max(24)..48).filter_map(|first| {
        let (a, b) = (usize::from(first), usize::from(first) + 24);
        let id = *races.target_races_by_turn.get(&first)?;
        (races.target_races_by_turn.get(&(first + 24)) == Some(&id)
            && matches!(schedule.slot_type[a], 1 | 2) && schedule.slot_type[b] == 2
            && schedule.grade[a] == 1 && schedule.grade[b] == 1)
            .then_some([u32::from(first), u32::from(first) + 24, id])
    }).collect()
}

pub(crate) fn apply_uaf_static_fields(
    input: &mut UafTurnInput,
    needs: &mut crate::vision_uaf_reading::ReadingNeeds,
    races: &RaceScheduleConfig,
    catalog: Option<&GameCatalog>,
    card_db: Option<&CardDatabase>,
    tracker: &VisionCareerTracker,
    profile: UafProfile<'_>,
) {
    let tid = tracker
        .uma_id
        .and_then(|id| u32::try_from(id).ok())
        .or(profile.trainee_id);
    input.trainee_id = tid;
    input.is_link_uma = tid
        .and_then(|id| i32::try_from(id).ok())
        .is_some_and(uma_core::uaf_is_link_uma);
    if let Some(bonus) = tid.and_then(|id| catalog?.trainee_five_status_bonus(id)) {
        input.five_status_bonus = bonus;
    } else {
        needs.need("uaf_five_status_bonus", "trainee_growth", None, true);
    }
    let goals = tid.and_then(|id| catalog?.trainee_goals(id));
    let story = goals.map(|goals| tracker.uaf.history.story(goals, input.turn, input.rule_turn.mandatory_race));
    let mut schedule = build_uaf_race_schedule(races, catalog, story.as_deref().unwrap_or_default());
    if let Some(today) = input.turn.checked_sub(1).and_then(|t| schedule.slot_type.get_mut(usize::from(t))) {
        if input.rule_turn.mandatory_race == Some(true) {
            *today = 1;
        } else if *today == 2 {
            // A race of ours would own the turn, and nothing would be asked.
            *today = 3;
        }
    }
    input.is_racing_turn = schedule.slot_type.map(|slot| slot == 1);
    if !schedule.enforce_catalog || story.is_none() {
        needs.need("uaf_race_calendar", "race_calendar", None, true);
    }
    tracker.uaf.history.project_races(input, &schedule, races, catalog);
    input.repeat_races = repeat_races(races, &schedule, input.turn);
    input.schedule = Some(schedule);

    let types = tracker.deck_slots.each_ref().map(|slot| {
        let cid = slot.as_ref()?.card_id?;
        card_db
            .and_then(|db| db.card_type(i32::try_from(cid).ok()?))
            .and_then(|v| u8::try_from(v).ok())
            .or_else(|| u8::try_from(catalog?.support_card_by_id(cid)?.card_type?).ok())
    });
    for (i, slot) in tracker.deck_slots.iter().enumerate() {
        let card = &mut input.cards[i];
        let ring = || tracker.bundle.iter().flat_map(|b| b.tiles.iter().flatten()).flat_map(|tile| &tile.partners)
            .any(|p| p.deck_slot == Some(i) && p.is_rainbow == Some(true));
        card.guest = match types[i] {
            Some(5 | 6) if input.friend.deck_slot == Some(i) => None,
            Some(6) if ring() => Some(UafGuest::Passion),
            Some(5 | 6) => Some(UafGuest::Unseen),
            _ => None,
        };
        let Some((id, lb)) = slot.as_ref().and_then(|s| s.card_id.zip(s.limit_break)) else { continue };
        input.support_ids[i] = Some(id * 10 + u32::from(lb));
        let Some(db) = card_db else { continue };
        // Formation owns missing IDs, limit breaks, and absent table entries. Some
        // unique effects also need all six card types before their channels exist.
        let Some((params, race_bonus)) = db.uaf_card_features(id as i32, lb, &types) else { continue };
        card.card_params = params;
        input.saihou += race_bonus;
        card.desired_hint_weight = profile.goal
            .and_then(|prefs| db.uaf_hint_target(id as i32, prefs, catalog)).unwrap_or_default();
    }
}

#[test]
fn p1c_mandatory_history_counts_participation_without_inventing_results() {
    let mut schedule = UafRaceSchedule::default();
    for i in [11, 26, 27] {
        schedule.slot_type[i] = 1;
    }
    let mut input = UafTurnInput { turn: 29, ..Default::default() };
    let history = crate::vision_uaf_state::VisionUafHistory::default();
    history.project_races(&mut input, &schedule, &Default::default(), None);
    assert_eq!(input.consecutive_race_turns, 2);
    assert_eq!((input.requested_races_missed, input.g1_wins, input.g2g3_wins), (0, 0, 0));
    // Nobody saw whether the race of that day was run, so it is not counted as missed.
    schedule.slot_type[24] = 2;
    history.project_races(&mut input, &schedule, &Default::default(), None);
    assert_eq!(input.requested_races_missed, 0);
}

#[cfg(test)]
#[path = "vision_uaf_contract_tests.rs"]
mod tests;

#[cfg(test)]
#[test]
fn only_a_win_still_to_come_can_cancel_next_years_race() {
    let mut schedule = UafRaceSchedule::default();
    for t in [42, 43, 44, 66, 67, 68] {
        (schedule.slot_type[t], schedule.grade[t]) = (2, 1);
    }
    let races = |skip| RaceScheduleConfig {
        skip_won_repeats: skip,
        target_races_by_turn: [(42, 1110), (43, 1015), (44, 1017), (66, 1110), (67, 1016), (68, 1017)].into(),
        ..Default::default()
    };
    let pairs = [[42, 66, 1110], [44, 68, 1017]];
    assert_eq!(repeat_races(&races(true), &schedule, 10), pairs);
    assert_eq!(repeat_races(&races(true), &schedule, 43), pairs);
    assert_eq!(repeat_races(&races(true), &schedule, 44), pairs[1..]);
    assert!(repeat_races(&races(false), &schedule, 10).is_empty());
    // A race the story fixes cannot be withdrawn, and a cancelled one is gone already.
    schedule.slot_type[66] = 1;
    schedule.slot_type[68] = 3;
    assert!(repeat_races(&races(true), &schedule, 10).is_empty());
}
