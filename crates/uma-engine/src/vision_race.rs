//! Race list navigation, entry confirmation, and paddock strategy.

use std::collections::HashSet;

use uma_brain::{GameCatalog, RaceGrade};
use uma_core::{
    ActionIntent, AnchorZone, Frame, InputLease, RaceScheduleConfig, RunningStyle, SceneId, ViewportMapper,
};
use uma_vision::{
    AnchoredRegion, ObservedPaddock, ObservedRaceCard, ObservedRaceGrade, ObservedRaceList,
    ScrollTrackConfig, measure_strip_scroll,
};

use crate::scenarios::{ScenarioContext, ScenarioRouter, career_actions::register_race, stop, tap, wait};
use crate::{ObservedControls, StallLevel, StallReport};

const MAX_SCAN_SWIPES: u8 = 16;
const MAX_UNREAD_PICTURES: u8 = 3;
const SWIPE_DURATION_MS: u32 = 450;
const SELECT_ACK_MS: u64 = 350;
const ENTER_COOLDOWN_MS: u64 = 900;
/// The turn belongs to the race from this tap on.
pub(crate) const CONFIRM_REGISTRATION: &str = "confirm race registration";

#[derive(Clone, Debug, PartialEq, Eq)]
struct CardSig {
    name: String,
    distance: Option<u32>,
    grade: Option<ObservedRaceGrade>,
    surface: Option<String>,
    track: Option<String>,
}

/// The artwork title reads differently from frame to frame, so a card the
/// catalog identifies goes by its catalog title. The maiden races of one day share
/// theirs, and no catalog lists them, so the course line alone names them.
fn card_sig(c: &ObservedRaceCard, turn: u16, catalog: Option<&GameCatalog>) -> CardSig {
    let known = catalog.and_then(|db| db.race_by_id(match_card_to_catalog(c, turn, db)?));
    let title = if c.grade == Some(ObservedRaceGrade::Maiden) { "零胜战" } else { &c.name_ocr };
    CardSig {
        name: normalize_text(known.map_or(title, |course| &course.name)),
        distance: c.distance_m,
        grade: c.grade,
        surface: c.surface.clone(),
        track: c.track_prefix.clone(),
    }
}

fn normalize_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '-' | '!' | '！' | '（' | '）' | '(' | ')'))
        .collect()
}

/// Match an observed race title against a catalog name, allowing a multi-character
/// parenthetical alias `A（B）` (e.g. `东京优骏（全国德比）`) to appear as `A`, `B`,
/// `AB`, or `BA`, while keeping single-character qualifiers like `（春）`/`（秋）` inseparable.
pub(super) fn race_title_matches(observed: &str, catalog_name: &str) -> bool {
    let obs = normalize_text(observed);
    if obs.is_empty() {
        return false;
    }
    if obs == normalize_text(catalog_name) {
        return true;
    }
    if let Some((a, rest)) = catalog_name.split_once(['（', '('])
        && let Some(b) = rest.strip_suffix(['）', ')'])
    {
        let (na, nb) = (normalize_text(a), normalize_text(b));
        if na.chars().count() >= 2 && nb.chars().count() >= 2 {
            return obs == na || obs == nb || obs == format!("{nb}{na}");
        }
    }
    false
}

pub(super) fn race_preview_matches(preview: &str, catalog_name: &str) -> bool {
    if race_title_matches(preview, catalog_name) {
        return true;
    }
    let norm = normalize_text(preview);
    if norm.contains(&normalize_text(catalog_name)) {
        return true;
    }
    // The track's Latin sign can stand behind the title: 初级HAKODA新人战.
    let bare = |s: &str| s.chars().filter(|c| !c.is_ascii_alphabetic()).collect::<String>();
    let name = bare(&normalize_text(catalog_name));
    if name.chars().count() >= 3 && bare(&norm).contains(&name) {
        return true;
    }
    if let Some((a, rest)) = catalog_name.split_once(['（', '('])
        && let Some(b) = rest.strip_suffix(['）', ')'])
    {
        let (na, nb) = (normalize_text(a), normalize_text(b));
        if na.chars().count() >= 2 && nb.chars().count() >= 2 {
            return norm.contains(&na) || norm.contains(&nb);
        }
    }
    false
}

/// A petal can leave just 都 of 京都. Only a whole known venue can
/// corroborate or contradict a race on either registration page.
fn known_venue<'a>(text: Option<&'a str>, db: &GameCatalog) -> Option<&'a str> {
    let text = text?;
    let venue = text.strip_suffix("赛场").unwrap_or(text);
    (!venue.is_empty() && db.all_races().any(|r| r.track.strip_suffix("赛场").unwrap_or(&r.track) == venue))
        .then_some(venue)
}

/// Project only an unambiguous observed course into the catalog namespace.
pub fn match_card_to_catalog(card: &ObservedRaceCard, turn: u16, catalog: &GameCatalog) -> Option<u32> {
    let name = normalize_text(&card.name_ocr);
    // No maiden race is in the data, and its course line can fit another race of the day.
    if name.is_empty() || card.grade == Some(ObservedRaceGrade::Maiden) {
        return None;
    }
    let venue = known_venue(card.track_prefix.as_deref(), catalog);
    let track_matches = |course: &uma_brain::CatalogRaceCourse| {
        venue.is_none_or(|t| course.track.is_empty() || course.track.starts_with(t))
    };
    let mut exact = catalog.all_races().filter(|course| {
        card.distance_m.is_none_or(|d| d == course.distance)
            && card.surface.as_ref().is_none_or(|s| *s == course.surface)
            && track_matches(course)
            && (course.turns.is_empty() || turn.checked_sub(1).is_some_and(|t| course.turns.contains(&t)))
            && race_title_matches(&card.name_ocr, &course.name)
    });
    if let Some(first) = exact.next() {
        return exact.next().is_none().then_some(first.id);
    }

    // Establish uniqueness before considering the OCR name or track. Unknown
    // dates, grades and missing card specs never authorize a selection.
    let day = turn.checked_sub(1)?;
    let (surface, distance, grade) = (card.surface.as_deref()?, card.distance_m?, observed_grade(card.grade?)?);
    let candidates: Vec<_> = catalog.all_races().filter(|course| {
        course.turns.contains(&day)
            && course.distance == distance
            && course.surface == surface
            && catalog_grade(&course.grade) == Some(grade)
            && track_matches(course)
    }).collect();
    if candidates.len() > 1 && venue.is_some() {
        return title_of_one(&name, &candidates);
    }
    let course = candidates.first()?;
    (candidates.len() == 1
        // The title is drawn as artwork and often misread. The printed course
        // line names the race by itself once the track is known too.
        && ((venue.is_some() && !course.track.is_empty())
            || one_title_edit(&name, &normalize_text(&course.name))))
        .then_some(course.id)
}

/// Races of one day can share the whole course line, such as 奥克斯 and 东京优骏.
/// A misread title still has characters that only one of them uses.
fn title_of_one(read: &str, races: &[&uma_brain::CatalogRaceCourse]) -> Option<u32> {
    let mut named = races.iter().filter(|race| read.chars().any(|c| {
        race.name.contains(c) && races.iter().all(|other| other.id == race.id || !other.name.contains(c))
    }));
    let race = named.next()?;
    named.next().is_none().then_some(race.id)
}

pub(crate) fn observed_grade(grade: ObservedRaceGrade) -> Option<RaceGrade> {
    Some(match grade {
        ObservedRaceGrade::G1 => RaceGrade::G1,
        ObservedRaceGrade::G2 => RaceGrade::G2,
        ObservedRaceGrade::G3 => RaceGrade::G3,
        ObservedRaceGrade::Op => RaceGrade::Op,
        ObservedRaceGrade::PreOp => RaceGrade::PreOp,
        ObservedRaceGrade::Maiden => RaceGrade::Maiden,
        ObservedRaceGrade::Special => return None,
    })
}

// A dropped/extra glyph, or one visually confusable CJK substitution.
// Arbitrary replacements would equate distinct titles such as 春季杯 and 秋季杯.
fn one_title_edit(read: &str, expected: &str) -> bool {
    let n = read.chars().count();
    let m = expected.chars().count();
    if n.min(m) < 2 || n.abs_diff(m) > 1 {
        return false;
    }
    let prefix = read.chars().zip(expected.chars()).take_while(|(a, b)| a == b).count();
    let mut a = read.chars().skip(prefix);
    let mut b = expected.chars().skip(prefix);
    if n == m {
        let (Some(x), Some(y)) = (a.next(), b.next()) else { return false };
        return ["国國囯", "全金", "杯怀柸", "日曰目", "本木", "马馬", "奖奬", "王玉"]
            .iter()
            .any(|group| group.contains(x) && group.contains(y))
            && a.eq(b);
    }
    let extra = if n > m { a.next() } else { b.next() };
    matches!(extra, Some('\u{4e00}'..='\u{9fff}')) && a.eq(b)
}

mod goals;
mod list_nav;
mod live;
mod offers;
mod registration;
use list_nav::{ListNav, ScanCoverage};
use offers::{OfferContext, OfferError, ScannedRaceEntry, choose_row};
pub(crate) use registration::CONSECUTIVE_UNDECIDED;
use registration::{EnteredRace, RaceScope};
pub(crate) use live::course_grades;
use uma_brain::race_planner::{FirstWinTracker, GoalRace, PlaceGoal, catalog_grade};
use uma_vision::race_list_scan::RaceConfirmModal;

#[derive(Default)]
pub struct VisionRaceController {
    scope: Option<RaceScope>,
    list: ListNav,
    last_list_frame: Option<u64>,
    last_enter_ms: Option<u64>,
    proposed_entry: Option<EnteredRace>,
    entered: Option<EnteredRace>,
    confirming_entry: bool,
    style: paddock::StyleChange,
    skipped_turns: HashSet<(String, u16)>,
    declined: bool,
    runs_today: Option<RaceScope>,
    answered: Option<RaceScope>,
    goal_fans_due: bool,
    pub(crate) first_win: FirstWinTracker,
    pending_finish: Option<live::PendingFinish>,
    printed_places: Option<goals::PrintedPlaces>,
    place_goal: Option<goals::GoalProgress>,
    /// The goal that today's race has to count for.
    objective: Option<PlaceGoal>,
    pub(crate) follow_reservations: bool,
    /// None asks the player. Neither that nor false holds up a goal race.
    pub(crate) allow_consecutive: Option<bool>,
    pub(crate) confirmation: Option<(u64, RaceConfirmModal)>,
}

impl VisionRaceController {
    pub(crate) fn clear_uncommitted(&mut self) {
        self.clear_navigation();
        self.pending_finish = None;
        self.objective = None;
    }

    /// This session tapped the entry that opened the dialog.
    pub(crate) fn owns_confirmation(&self) -> bool {
        self.confirming_entry
    }

    fn clear_navigation(&mut self) {
        self.list = ListNav::default();
        self.last_list_frame = None;
        self.last_enter_ms = None;
        self.style = paddock::StyleChange::default();
        self.proposed_entry = None;
        self.confirming_entry = false;
        self.confirmation = None;
    }

    pub(crate) fn sync_turn(&mut self, ctx: &ScenarioContext<'_>) {
        let game = ctx.game;
        if self.scope.as_ref().is_none_or(|scope| !scope.matches(game)) {
            self.clear_navigation();
            self.skipped_turns.clear();
            self.declined = false;
            self.entered = None;
            self.goal_fans_due = false;
            self.scope = Some(RaceScope::from(game));
        }
        if matches!(ctx.screen.scene, SceneId::CultivationLobby | SceneId::Training) {
            if ctx.goal_fan_urgency.is_some() || ctx.goal_judged {
                self.goal_fans_due = ctx.goal_fans_due();
            }
            // A return to the turn picker withdraws the previous entry.
            self.entered = None;
        }
    }

    pub(crate) fn is_turn_skipped(&self, run_id: &str, turn: u16) -> bool {
        self.skipped_turns.contains(&(run_id.to_owned(), turn))
            || (self.declined
                && self
                    .scope
                    .as_ref()
                    .is_some_and(|s| s.run_id == run_id && s.turn == turn))
    }

    pub(crate) fn note_dispatched(&mut self, frame_id: u64, now_ms: u64, intent: &ActionIntent) {
        match intent {
            ActionIntent::Tap { reason, .. } if reason == "exit race list: no eligible race" => {
                if self.list.coverage == ScanCoverage::Complete
                    && self.list.exit_proposed
                    && let Some(scope) = &self.scope
                {
                    self.skipped_turns.insert((scope.run_id.clone(), scope.turn));
                    self.list.exit_proposed = false;
                }
                self.last_enter_ms = Some(now_ms);
            }
            ActionIntent::Tap { reason, .. } if reason == "decline optional consecutive race" => {
                self.declined = true;
                self.entered = None;
            }
            ActionIntent::Tap { reason, .. } if reason == "enter race" => {
                self.last_enter_ms = Some(now_ms);
            }
            ActionIntent::Tap { reason, .. }
                if matches!(reason.as_str(), "enter goal race" | "enter planned race") =>
            {
                self.entry_dispatched(now_ms);
            }
            ActionIntent::Tap { reason, .. }
                if matches!(reason.as_str(), "select planned race" | "select goal race") => {}
            ActionIntent::Tap { reason, .. } if reason == "open paddock strategy modal" => {
                self.style.opening = true;
                self.style.sent_ms = now_ms;
            }
            ActionIntent::Tap { reason, .. } if reason == "select race running style" => {
                self.style.selected = self.style.proposed.take();
                self.style.sent_ms = now_ms;
            }
            ActionIntent::Tap { reason, .. } if reason == "confirm race running style" => {
                self.style.awaiting_readback = self.style.proposed.take();
                self.style.selected = None;
                self.style.opening = false;
                self.style.sent_ms = now_ms;
            }
            ActionIntent::Tap { reason, .. } if reason == CONFIRM_REGISTRATION => {
                self.last_enter_ms = Some(now_ms);
            }
            ActionIntent::Swipe { reason, .. } if reason.starts_with("scroll race list ") => {
                self.list.scroll_dispatched();
            }
            _ => return,
        }
        self.last_list_frame = Some(frame_id);
    }

    fn enter_cooling_down(&self, now_ms: u64) -> bool {
        self.last_enter_ms
            .is_some_and(|t| now_ms.saturating_sub(t) < ENTER_COOLDOWN_MS)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drive(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        router: &mut ScenarioRouter,
        ctx: &ScenarioContext<'_>,
        controls: &ObservedControls,
        catalog: Option<&GameCatalog>,
        now_ms: u64,
    ) -> Option<(ActionIntent, StallReport)> {
        if !ctx.screen.stable
            || !ctx.game.fresh
            || ctx.game.input_lease != InputLease::Auto
            || ctx.awaiting_receipt
        {
            return None;
        }
        let confirmation = self.confirmation.take();
        self.sync_turn(ctx);
        let intent = if let Some((_, modal)) = confirmation.filter(|(id, _)| *id == ctx.screen.frame_id) {
            if self.enter_cooling_down(now_ms) {
                wait("await race entry transition")
            } else {
                self.reconcile_registration(ctx.game, &modal, controls.paid_race, catalog)
            }
        } else {
            if !matches!(ctx.screen.scene, SceneId::Unknown | SceneId::RaceEntry) {
                self.clear_navigation();
            }
            if ctx.screen.scene != SceneId::RaceEntry || ctx.race_turn.is_some() {
                return None;
            } else if let Some(paddock) = controls.paddock.as_ref() {
                self.confirming_entry = false;
                let intent = self.drive_paddock(frame, mapper, ctx, paddock).unwrap_or_else(|| {
                    match (paddock, controls.paddock_navigation) {
                        (ObservedPaddock::PaddockView { .. }, Some(nav)) => nav.advance(router, ctx),
                        _ => wait("await paddock controls"),
                    }
                });
                if matches!(intent, ActionIntent::Tap { .. }) {
                    router.note_sweep_progress(now_ms);
                }
                intent
            } else {
                self.drive_race_list(
                    frame,
                    mapper,
                    router,
                    ctx,
                    controls.race_list.as_ref()?,
                    controls.paid_race,
                    catalog,
                    now_ms,
                )
            }
        };
        let stall = router.evaluate_watchdog(now_ms, ctx.screen.scene, ctx.downloading);
        if stall.level == StallLevel::Critical {
            return Some((stop(&stall.reason), stall));
        }
        Some((intent, stall))
    }
}

#[path = "vision_race_paddock.rs"]
mod paddock;
pub use paddock::PaddockNavigation;

#[cfg(test)]
#[path = "vision_race_tests.rs"]
mod tests;
