use super::{
    RaceOffer, RaceTurnContext, grade_value, meets_aptitude, scenario_allows_optional_race_0based,
    scheduled_target,
};
use crate::GameCatalog;
use uma_core::{RaceScheduleConfig, ScenarioKind};

/// A verified failing grade excludes the offer even when the other grade is
/// unreadable. Marks are only a substitute when neither letter floor is set.
pub fn dated_aptitude(
    cfg: &RaceScheduleConfig,
    surface: Option<u8>,
    distance: Option<u8>,
    marks: Option<u8>,
) -> Option<bool> {
    let surface_floor = cfg.min_surface_aptitude_grade.or(cfg.min_aptitude_grade);
    let distance_floor = cfg.min_distance_aptitude_grade.or(cfg.min_aptitude_grade);
    if surface_floor.is_none() && distance_floor.is_none() {
        let minimum = surface.zip(distance).map(|(a, b)| a.min(b));
        if cfg.smart_optional_race && minimum.is_none() && marks.is_none() {
            return None;
        }
        return Some(meets_aptitude(cfg, minimum, marks));
    }

    // The list stars a surface or distance from B on. Two stars prove both.
    let starred = (marks == Some(2)).then_some(5);
    let check = |floor: Option<char>, observed: Option<u8>| match floor {
        None => Some(true),
        Some(letter) => {
            let floor = grade_value(letter)?;
            match observed.filter(|&v| v <= 7) {
                Some(grade) => Some(grade >= floor),
                None => starred.filter(|&proven| proven >= floor).map(|_| true),
            }
        }
    };
    match (check(surface_floor, surface), check(distance_floor, distance)) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

pub(super) fn eligible_offer<'a>(
    ctx: &'a RaceTurnContext,
    cfg: &RaceScheduleConfig,
    catalog: Option<&GameCatalog>,
) -> Option<&'a RaceOffer> {
    let day = ctx.turn.checked_sub(1)?;
    if !scenario_allows_optional_race_0based(ctx.scenario.unwrap_or(ScenarioKind::Uaf), day) {
        return None;
    }
    let catalog = catalog?;
    let id = scheduled_target(cfg, catalog, day)?;
    if ctx.current_fans < catalog.race_by_id(id)?.required_fans {
        return None;
    }
    let offer = ctx.available_races.iter().find(|offer| offer.race_id == id)?;
    let axes = ctx.surface_distance_aptitudes.get(&id).copied().or_else(|| {
        // An aggregate reading is enough only when both axes share their policy.
        if cfg.min_surface_aptitude_grade.is_some() || cfg.min_distance_aptitude_grade.is_some() {
            return None;
        }
        let minimum = ctx.course_aptitudes.get(&id).copied()?;
        Some((Some(minimum), Some(minimum)))
    });
    let (surface, distance) = axes.unwrap_or_default();
    (dated_aptitude(cfg, surface, distance, None) == Some(true)).then_some(offer)
}

/// Map confirmed classic-year victories to the same course one year later.
/// The caller supplies past, catalog-verified wins only. A scenario goal can
/// still require the course, independent of the player's optional requests.
pub fn project_won_repeats(
    cfg: &mut RaceScheduleConfig,
    classic_wins: impl IntoIterator<Item = (u16, u32)>,
) {
    cfg.completed_repeats.clear();
    if !cfg.skip_won_repeats || cfg.target_races_by_turn.is_empty() {
        return;
    }
    for (turn0, id) in classic_wins {
        if (24..48).contains(&turn0) && cfg.target_races_by_turn.get(&(turn0 + 24)) == Some(&id) {
            cfg.completed_repeats.insert(turn0 + 24, id);
        }
    }
}
