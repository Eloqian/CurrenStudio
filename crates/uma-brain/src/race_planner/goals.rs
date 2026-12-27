//! Career goals that ordinary training misses: finishes that have to be collected, and fans.
//! Today's race is due once the later days no longer cover the rest with one race to spare.
use super::{RaceGrade, scenario_allows_optional_race_0based, scheduled_target};
use crate::{CatalogRaceCourse, GameCatalog};
use uma_core::{RaceScheduleConfig, ScenarioKind};

/// The lowest payout among the maiden races and debuts of the client.
pub const FIRST_WIN_FANS: u32 = 500;

/// A day (from 0) of the story, with the race where it is always the same one.
pub type StoryRace = (u8, Option<u32>);

/// Finish `rank` or better in `count` races of `grade` or higher. Turns count from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceGoal {
    pub from: u16,
    pub deadline: u16,
    pub grade: RaceGrade,
    pub rank: u8,
    pub count: u8,
}

impl PlaceGoal {
    pub fn runs_on(&self, turn: u16) -> bool {
        (self.from..=self.deadline).contains(&turn)
    }

    /// `RaceGrade` runs from the highest grade down.
    pub fn counts(&self, grade: RaceGrade) -> bool {
        grade <= self.grade
    }
}

#[derive(Debug, Clone, Default)]
pub struct CareerGoals {
    /// Races every branch of the story has on the same day.
    pub races: Vec<StoryRace>,
    /// Races whose day depends on the branch. The default branch comes first. A single day
    /// belongs to a race that not every career has.
    pub branches: Vec<Vec<StoryRace>>,
    pub places: Vec<PlaceGoal>,
    /// The day of a goal and the fans it asks for.
    pub fans: Vec<(u8, u32)>,
}

impl CareerGoals {
    /// The story races as far as the career has shown them. `raced` says whether a day went to
    /// a race, and is None for a day still to come or not seen.
    pub fn story(&self, today: u8, raced: impl Fn(u8) -> Option<bool>) -> Vec<StoryRace> {
        let branch = |days: &Vec<StoryRace>| {
            // The race may have been run on a day that passed unseen.
            let unseen = days.iter().any(|&(day, _)| day < today && raced(day).is_none());
            days.iter().find(|&&(day, _)| raced(day) == Some(true))
                .or_else(|| days.iter().find(|&&(day, _)| !unseen && day >= today && raced(day).is_none()))
                .copied()
        };
        self.races.iter().copied().filter(|&(day, _)| raced(day) != Some(false))
            .chain(self.branches.iter().filter_map(branch))
            .collect()
    }

    /// The fans the next goal asks for, which the lobby counts down to.
    pub fn next_fans(&self, today: u8, catalog: &GameCatalog) -> Option<u32> {
        let race = |&(day, id): &StoryRace| (day, id.and_then(|id| Some(catalog.race_by_id(id)?.required_fans)));
        self.fans.iter().map(|&(day, fans)| (day, Some(fans)))
            .chain(self.races.iter().map(race))
            // Which race comes next is open until the story has chosen its branch.
            .chain(self.branches.iter().flatten().map(|&(day, _)| (day, None)))
            .filter(|&(day, _)| day >= today)
            .min_by_key(|&(day, _)| day)?.1
    }
}

/// What today's race is needed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalRace {
    Places,
    /// Fans for a goal, or for the entry to a race that a goal counts.
    Fans,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fans {
    pub at_least: u32,
    pub exact: bool,
}

/// What the days up to a goal still offer. Days count from 0.
pub struct RaceOutlook<'a> {
    pub catalog: &'a GameCatalog,
    pub cfg: &'a RaceScheduleConfig,
    pub today: u16,
    pub fans: Option<Fans>,
    /// Whether surface and distance suit the trainee. A grade that was not read speaks against
    /// no race, or she would have to race on every day until it is.
    pub suits: &'a dyn Fn(&CatalogRaceCourse) -> bool,
}

impl RaceOutlook<'_> {
    /// The races of a day. A race the player planned is the only one of its day.
    fn races(&self, day: u16) -> impl Iterator<Item = &CatalogRaceCourse> {
        let planned = scheduled_target(self.cfg, self.catalog, day);
        let open = scenario_allows_optional_race_0based(ScenarioKind::Uaf, day);
        self.catalog.all_races().filter(move |race| {
            open && race.turns.contains(&day) && planned.is_none_or(|id| id == race.id)
        })
    }

    /// Races today that may take her. The list settles it while the fans are not certain.
    fn today(&self) -> impl Iterator<Item = &CatalogRaceCourse> {
        self.races(self.today)
            .filter(|race| self.fans.is_none_or(|fans| !fans.exact || race.required_fans <= fans.at_least))
    }

    /// Whether the days after today, up to but without `deadline`, leave some of the `missing`
    /// fans to today. None while her fans are not known.
    pub fn fans_due(&self, deadline: u16, missing: u32) -> Option<bool> {
        let fans = self.fans?.at_least;
        let later = self.today + 1..deadline;
        // A lost race also closes the ones its fans would have opened.
        let without_one = later.clone().map(|lost| self.wins(later.clone(), Some(lost), fans)).min();
        if without_one.is_some_and(|least| least >= missing) {
            return Some(false);
        }
        // She earns little where she does not fit, so that is for when nothing else is left.
        let short = self.wins(later, None, fans) < missing;
        Some(self.today().any(|race| short || (self.suits)(race)))
    }

    /// The fans of a win in the best race that is open on each day, but for the day that is `lost`.
    fn wins(&self, days: std::ops::Range<u16>, lost: Option<u16>, fans: u32) -> u32 {
        days.filter(|&day| lost != Some(day)).fold(0, |won, day| {
            won + self.races(day).filter(|race| race.required_fans <= fans + won && (self.suits)(race))
                .map(|race| race.win_fans).max().unwrap_or(0)
        })
    }

    /// What today's race has to do for a goal with at most `missing` finishes to go.
    pub fn places_due(&self, goal: &PlaceGoal, missing: u8) -> Option<GoalRace> {
        let last = goal.deadline - 1;
        let counts = |race: &&CatalogRaceCourse| catalog_grade(&race.grade).is_some_and(|grade| goal.counts(grade));
        let enters = |race: &CatalogRaceCourse| self.fans.is_some_and(|fans| race.required_fans <= fans.at_least);
        // It is not recorded whether a race on the last turn still counts, so none is left for it.
        let sure = (self.today + 1..last)
            .filter(|&day| self.races(day).filter(counts).any(|race| enters(race) && (self.suits)(race)))
            .count();
        if sure > usize::from(missing) {
            return None;
        }
        if self.today().filter(counts).any(|race| (self.suits)(race) || sure < usize::from(missing)) {
            return Some(GoalRace::Places);
        }
        let fans = self.fans?.at_least;
        let (needed, day) = (self.today + 1..=last)
            .flat_map(|day| self.races(day).filter(counts).map(move |race| (race.required_fans, day)))
            .filter(|&(needed, _)| needed > fans)
            .min()?;
        self.fans_due(day, needed - fans)?.then_some(GoalRace::Fans)
    }
}

pub fn catalog_grade(label: &str) -> Option<RaceGrade> {
    use RaceGrade::*;
    match label.trim().to_ascii_uppercase().as_str() {
        "G1" | "GI" | "GⅠ" | "Gⅰ" => Some(G1),
        "G2" | "GII" | "GⅡ" | "Gⅱ" => Some(G2),
        "G3" | "GIII" | "GⅢ" | "Gⅲ" => Some(G3),
        "OP" => Some(Op),
        "PRE-OP" => Some(PreOp),
        "MAIDEN" => Some(Maiden),
        _ => None,
    }
}

#[cfg(test)]
#[path = "goals_tests.rs"]
mod tests;
