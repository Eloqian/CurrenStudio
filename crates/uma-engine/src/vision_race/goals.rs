//! What the next career goal still asks for, and whether today's turn has to serve it.
use super::*;
use crate::vision_aptitudes::AptitudeTracker;
use crate::vision_career::VisionCareerTracker;
use uma_brain::race_planner::{CareerGoals, FIRST_WIN_FANS, Fans, RaceOutlook};

/// A goal that counts finishes and how far the career is with it.
#[derive(Debug)]
pub(crate) struct GoalProgress {
    scope: RaceScope,
    pub goal: PlaceGoal,
    /// At most this many finishes are missing.
    missing: u8,
    /// Every turn that can have counted was seen, so `missing` is exact.
    known: bool,
}

impl GoalProgress {
    pub(crate) fn done(&self) -> Option<u8> {
        self.known.then(|| self.goal.count.saturating_sub(self.missing))
    }
}

/// The finishes a notice of the game named as missing, and when.
pub(super) struct PrintedPlaces {
    scope: RaceScope,
    missing: u8,
}

impl VisionRaceController {
    pub(crate) fn place_goal(&self, game: &crate::CommittedSnapshot) -> Option<&GoalProgress> {
        self.place_goal.as_ref().filter(|goal| goal.scope.matches(game))
    }

    fn collects_places(&self) -> bool {
        self.place_goal.as_ref().is_some_and(|goal| goal.missing > 0)
    }

    /// Whether the list has to be searched for fans. The goal line speaks for a fan goal only.
    pub(super) fn note_listed_deficit(&mut self, remaining: Option<u32>, dated: bool) {
        if let Some(remaining) = remaining
            && !self.collects_places()
        {
            // With a dated plan the lobby has decided whether today is needed for fans.
            self.goal_fans_due = remaining > 0 && (!dated || self.goal_fans_due);
        }
    }

    /// Call after `bind_live`, so a finish that was just accepted counts.
    pub(crate) fn bind_goals(
        &mut self,
        ctx: &mut ScenarioContext<'_>,
        controls: &ObservedControls,
        aptitudes: &AptitudeTracker,
        tracker: &VisionCareerTracker,
        catalog: Option<&GameCatalog>,
    ) {
        self.place_goal = None;
        self.objective = None;
        let game = ctx.game;
        let (Some(turn), Some(db)) = (game.valid_turn(), catalog) else { return };
        let trainee = tracker.uma_id.and_then(|id| u32::try_from(id).ok()).or(ctx.config.prep.trainee_id);
        let Some(goals) = trainee.filter(|_| !tracker.uaf.career_doubted).and_then(|id| db.trainee_goals(id)) else { return };
        if let Some(goal) = goals.places.iter().find(|goal| goal.runs_on(turn)) {
            if let Some((missing, _)) = controls.race.goal_places_missing.filter(|&(_, rank)| rank == goal.rank) {
                self.printed_places = Some(PrintedPlaces { scope: RaceScope::from(game), missing });
            }
            self.place_goal = Some(self.progress(game, *goal, &tracker.uaf.history, db));
        }
        let turn_page = matches!(ctx.screen.scene, SceneId::CultivationLobby | SceneId::Training);
        if !turn_page && controls.race_list.is_none() || self.first_win.outstanding(&game.identity) == Some(true) {
            return;
        }
        let suits = |course: &uma_brain::CatalogRaceCourse| {
            let grades = aptitudes.last_read(live::course_surface(course), Some(course.distance));
            [grades.surface, grades.distance].into_iter().flatten().all(|grade| offers::suited(grade as u8))
        };
        let outlook = RaceOutlook {
            catalog: db, cfg: &ctx.config.races, today: turn - 1,
            fans: self.fans(ctx, controls, tracker, goals, db), suits: &suits,
        };
        if let Some(open) = self.place_goal.as_ref().filter(|open| open.missing > 0) {
            ctx.goal_race = outlook.places_due(&open.goal, open.missing);
            ctx.goal_judged = true;
            let open_to_all = RaceOutlook { fans: Some(Fans { at_least: u32::MAX, exact: false }), ..outlook };
            ctx.goal_places_short = open_to_all.places_due(&open.goal, open.missing) == Some(GoalRace::Places);
            self.objective = (ctx.goal_race == Some(GoalRace::Places)).then_some(open.goal);
            if !turn_page {
                // The list prints her exact fans, so it overrules the lobby.
                self.goal_fans_due = ctx.goal_race == Some(GoalRace::Fans);
            }
        } else if turn_page
            && ctx.config.races.goal_check_lead_turns > 0
            && let Some((left, missing @ 1..)) = ctx.goal_fan_urgency
            && let Some(due) = outlook.fans_due(turn - 1 + left, missing)
        {
            ctx.goal_race = due.then_some(GoalRace::Fans);
            ctx.goal_judged = true;
        }
        if turn_page && ctx.goal_race.is_some() {
            // Like a goal race, it is run as the third in a row too.
            self.runs_today = Some(RaceScope::from(game));
        }
    }

    fn progress(
        &self, game: &crate::CommittedSnapshot, goal: PlaceGoal,
        history: &crate::vision_uaf_state::VisionUafHistory, db: &GameCatalog,
    ) -> GoalProgress {
        let printed = self.printed_places.as_ref()
            .filter(|p| p.scope.same_run(game) && goal.runs_on(p.scope.turn) && p.scope.turn <= game.turn);
        let left = |total: u8, turns| {
            let (placed, seen) = history.placed(&goal, turns, db);
            (total.saturating_sub(placed), seen)
        };
        let (missing, known) = match printed {
            None => left(goal.count, goal.from..game.turn),
            Some(notice) => {
                let turn = notice.scope.turn;
                // The notice can stand before or after the race of its own turn. That finish is
                // only taken off when the history had the same number before it.
                let stood_before = left(goal.count, goal.from..turn).0 == notice.missing;
                let (with_own, seen) = left(notice.missing, turn..game.turn);
                let (later, _) = left(notice.missing, turn + 1..game.turn);
                (if stood_before { with_own } else { later }, seen && (stood_before || with_own == later))
            }
        };
        GoalProgress { scope: RaceScope::from(game), goal, missing, known }
    }

    /// The fans printed in the list of today, or those the goal line leaves to the goal.
    /// Otherwise the count that was read last, because races only add to it.
    fn fans(
        &self, ctx: &ScenarioContext<'_>, controls: &ObservedControls, tracker: &VisionCareerTracker,
        goals: &CareerGoals, db: &GameCatalog,
    ) -> Option<Fans> {
        let listed = controls.race_list.as_ref().and_then(|list| list.current_fans)
            .or_else(|| self.scope.as_ref().filter(|scope| scope.matches(ctx.game)).and(self.list.current_fans));
        let line = ctx.goal_fan_urgency.filter(|&(_, missing)| missing > 0)
            .and_then(|(_, missing)| goals.next_fans((ctx.game.turn - 1) as u8, db)?.checked_sub(missing));
        if let Some(exact) = listed.or(line) {
            return Some(Fans { at_least: exact, exact: true });
        }
        let won = FIRST_WIN_FANS + tracker.uaf.history.fans_won(db);
        Some(Fans { at_least: tracker.known_fans?.max(won), exact: false })
    }
}

#[cfg(test)]
#[path = "goals_tests.rs"]
mod tests;
