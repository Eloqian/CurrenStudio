//! The optional race dates of the settings as they stand on this turn.
use crate::CommittedSnapshot;
use uma_brain::GameCatalog;
use uma_core::RaceScheduleConfig;

/// A repeat that was won and a race her aptitudes rule out are not planned any more.
pub(crate) fn bind_uaf_dates(
    game: &CommittedSnapshot,
    tracker: &crate::vision_career::VisionCareerTracker,
    aptitudes: &crate::vision_aptitudes::AptitudeTracker,
    cfg: &mut RaceScheduleConfig,
    catalog: Option<&GameCatalog>,
) {
    cfg.completed_repeats.clear();
    cfg.skipped_dates.clear();
    if tracker.turn_bundle(game).is_some() {
        tracker.uaf.history.project_repeat_wins(cfg, catalog, game.turn);
    }
    let Some(db) = catalog else { return };
    for (&day, &id) in &cfg.target_races_by_turn {
        let Some(course) = db.race_by_id(id) else { continue };
        let (surface, distance) = crate::vision_race::course_grades(aptitudes, course);
        if uma_brain::race_planner::dated_aptitude(cfg, surface, distance, None) == Some(false) {
            cfg.skipped_dates.insert(day);
        }
    }
}
