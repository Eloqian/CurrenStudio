//! A visual offer may lack a catalog identity or a readable reward.
use super::*;
use uma_brain::race_planner::{dated_aptitude, grade_value, meets_aptitude};

#[derive(Debug)]
pub(super) struct ScannedRaceEntry {
    pub key: CardSig,
    pub catalog_id: Option<u32>,
    pub expected_fans: Option<u32>,
    surface_grade: Option<u8>,
    distance_grade: Option<u8>,
    marks: Option<u8>,
    unavailable: bool,
    is_reserved: bool,
    scheduled_today: bool,
    required_fans: Option<u32>,
    /// The printed badge, or the grade the race always has.
    grade: Option<RaceGrade>,
}

/// B or better.
pub(super) fn suited(grade: u8) -> bool {
    grade >= 5
}

impl ScannedRaceEntry {
    pub fn read(card: &ObservedRaceCard, turn: u16, catalog: Option<&GameCatalog>) -> Self {
        let catalog_id = catalog.and_then(|db| match_card_to_catalog(card, turn, db));
        let scheduled = catalog_id.and_then(|id| catalog?.race_by_id(id));
        Self {
            key: card_sig(card, turn, catalog),
            catalog_id,
            expected_fans: card.expected_fans,
            surface_grade: card.surface_grade.and_then(grade_value),
            distance_grade: card.distance_grade.and_then(grade_value),
            marks: card.aptitude_marks,
            unavailable: card.is_unavailable,
            is_reserved: card.is_reserved,
            required_fans: scheduled.map(|course| course.required_fans),
            grade: card.grade.and_then(observed_grade).or_else(|| catalog_grade(&scheduled?.grade)),
            scheduled_today: scheduled
                .is_some_and(|course| turn.checked_sub(1).is_some_and(|day| course.turns.contains(&day))),
        }
    }

    /// An unread badge could still be the one of a maiden race.
    pub fn is_no_maiden(&self) -> bool {
        self.key.grade.is_some_and(|grade| grade != ObservedRaceGrade::Maiden)
    }

    /// Surface and distance both suit the trainee.
    fn suits(&self) -> bool {
        self.surface_grade.zip(self.distance_grade)
            .map_or(self.marks == Some(2), |(surface, distance)| suited(surface) && suited(distance))
    }
}

#[derive(Default)]
pub(super) struct OfferContext<'a> {
    pub dated_target: Option<&'a uma_brain::CatalogRaceCourse>,
    pub dated_aptitudes: (Option<u8>, Option<u8>),
    pub current_fans: Option<u32>,
    pub fan_goal: bool,
    pub first_win: bool,
    pub objective: Option<&'a PlaceGoal>,
    pub follow_reservations: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum OfferError {
    MissingFans,
    UnreadableReward,
    AmbiguousReservation,
    UnresolvedIdentity,
}

fn dated_row<'a>(
    rows: &'a [ScannedRaceEntry],
    cfg: &RaceScheduleConfig,
    ctx: &OfferContext<'_>,
) -> Result<Option<&'a ScannedRaceEntry>, OfferError> {
    let Some(target) = ctx.dated_target else { return Ok(None) };
    let Some(row) = rows.iter().find(|r| r.catalog_id == Some(target.id)) else {
        // An unidentified row with compatible course details may still be our target.
        let unresolved = rows.iter().any(|r| {
            r.catalog_id.is_none() && !r.unavailable
                && r.key.distance.is_none_or(|d| d == target.distance)
                && r.key.surface.as_ref().is_none_or(|s| s == &target.surface)
                && r.grade.zip(catalog_grade(&target.grade)).is_none_or(|(a, b)| a == b)
        });
        return if unresolved { Err(OfferError::UnresolvedIdentity) } else { Ok(None) };
    };
    let fans = ctx.current_fans.map(|f| f >= target.required_fans);
    let aptitude = dated_aptitude(
        cfg, row.surface_grade.or(ctx.dated_aptitudes.0),
        row.distance_grade.or(ctx.dated_aptitudes.1), row.marks,
    );
    if row.unavailable || fans == Some(false) || aptitude == Some(false) {
        return Ok(None);
    }
    if target.required_fans > 0 && fans.is_none() {
        return Err(OfferError::MissingFans);
    }
    // The player planned this race. Only a grade that is known to be too low speaks against it.
    Ok(Some(row))
}

pub(super) fn choose_row<'a>(
    rows: &'a [ScannedRaceEntry],
    cfg: &RaceScheduleConfig,
    ctx: &OfferContext<'_>,
) -> Result<Option<&'a ScannedRaceEntry>, OfferError> {
    let dated = !cfg.target_races_by_turn.is_empty();
    if dated && !ctx.first_win {
        let target = dated_row(rows, cfg, ctx)?;
        if target.is_some() || !ctx.fan_goal && ctx.objective.is_none() {
            return Ok(target);
        }
    }
    // Where the career would end otherwise, an unsuited race is still better than none.
    let rescue = dated || ctx.first_win || ctx.objective.is_some();
    let eligible = rows.iter().filter(|row| {
        !row.unavailable
            && ctx
                .current_fans
                .zip(row.required_fans)
                .is_none_or(|(fans, required)| fans >= required)
            && (rescue || meets_aptitude(
                cfg, row.surface_grade.zip(row.distance_grade).map(|(s, d)| s.min(d)), row.marks,
            ))
    });
    // The catalog lists no such race. Its badge and course line name it well enough.
    if ctx.first_win {
        return Ok(eligible.rev()
            .filter(|row| row.grade == Some(RaceGrade::Maiden))
            .max_by_key(|row| (row.suits(), row.expected_fans)));
    }
    if let Some(goal) = ctx.objective {
        // The place counts, and the lowest grade that qualifies has the weakest runners.
        let best = eligible
            .rev()
            .filter(|row| row.grade.is_some_and(|grade| goal.counts(grade)))
            .max_by_key(|row| (row.catalog_id.is_some(), row.suits(), row.grade, row.expected_fans));
        // A race nobody can name is not entered. One race is kept in reserve for such a day.
        return Ok(best.filter(|row| row.catalog_id.is_some()));
    }
    // An unsuited runner places low and earns few of the printed fans.
    if dated {
        return Ok(eligible.rev()
            .filter(|row| row.catalog_id.is_some() && row.expected_fans.is_some_and(|fans| fans > 0))
            .max_by_key(|row| (row.suits(), row.expected_fans)));
    }
    let g1 = |row: &ScannedRaceEntry| row.key.grade == Some(ObservedRaceGrade::G1);
    let prefer_g1 = !ctx.fan_goal && cfg.enable_optional_g1 && eligible.clone().any(g1);
    if !ctx.fan_goal {
        if ctx.follow_reservations {
            let mut reserved = eligible
                .clone()
                .filter(|row| row.is_reserved && row.scheduled_today);
            if let Some(row) = reserved.next() {
                return if reserved.next().is_none() {
                    Ok(Some(row))
                } else {
                    Err(OfferError::AmbiguousReservation)
                };
            }
        }
        if !prefer_g1
            && (!cfg.enable_fan_farming
                || cfg.target_fans == 0
                || ctx.current_fans.ok_or(OfferError::MissingFans)? >= cfg.target_fans)
        {
            return Ok(None);
        }
    }
    let mut best = None;
    let mut unidentified = false;
    for row in eligible.filter(|row| !prefer_g1 || g1(row)) {
        if row.catalog_id.is_none() {
            unidentified = true;
            continue;
        }
        let fans = row.expected_fans.ok_or(OfferError::UnreadableReward)?;
        if ctx.fan_goal && fans == 0 {
            continue;
        }
        // The same holds for a goal that needs fans.
        let worth = (ctx.fan_goal && row.suits(), fans);
        if best.is_none_or(|(previous, _)| worth > previous) {
            best = Some((worth, row));
        }
    }
    if best.is_none() && unidentified {
        return Err(OfferError::UnresolvedIdentity);
    }
    Ok(best.map(|(_, row)| row))
}
