//! Registration authority survives result and retry pages, independently of list coverage.
use super::*;
use crate::CommittedSnapshot;
use uma_core::SourceEpoch;
use uma_vision::race_list_scan::RaceConfirmKind;

/// The setting leaves the answer to the player.
pub(crate) const CONSECUTIVE_UNDECIDED: &str = "consecutive race requires explicit approval";

#[derive(Debug, Clone)]
pub(crate) struct RaceScope {
    pub instance_id: String,
    pub run_id: String,
    pub source_epoch: SourceEpoch,
    pub turn: u16,
}

impl From<&CommittedSnapshot> for RaceScope {
    fn from(game: &CommittedSnapshot) -> Self {
        Self {
            instance_id: game.identity.instance_id.clone(),
            run_id: game.identity.run_id.clone(),
            source_epoch: game.identity.source_epoch,
            turn: game.turn,
        }
    }
}

impl RaceScope {
    pub(super) fn matches(&self, game: &CommittedSnapshot) -> bool {
        self.turn == game.turn && self.same_run(game)
    }

    pub(super) fn same_run(&self, game: &CommittedSnapshot) -> bool {
        self.source_epoch == game.identity.source_epoch
            && self.instance_id == game.identity.instance_id
            && self.run_id == game.identity.run_id
    }
}

#[derive(Debug)]
pub(crate) struct EnteredRace {
    pub scope: RaceScope,
    pub race_id: u32,
    pub grade: Option<ObservedRaceGrade>,
    title: String,
    course: Option<uma_vision::race_list_scan::PrintedCourse>,
    mandatory: bool,
}

impl EnteredRace {
    /// An unreadable title needs an unambiguous course on the dispatched day.
    fn matches_dialog(&self, modal: &RaceConfirmModal, catalog: Option<&GameCatalog>) -> bool {
        let title = modal.displayed_title.as_deref();
        let named = title.is_some_and(|t| race_title_matches(t, &self.title));
        let Some((venue, surface, distance)) = &modal.course else { return named };
        let row = self.course.as_ref();
        if row.is_some_and(|(_, s, d)| s != surface || d != distance) {
            return false;
        }
        let listed = row.and_then(|(v, _, _)| v.as_deref());
        // Even a maiden race missing from the catalog uses a known venue.
        let (venue, listed) = match catalog {
            Some(db) if db.all_races().any(|r| !r.track.is_empty()) =>
                (known_venue(venue.as_deref(), db), known_venue(listed, db)),
            _ => (venue.as_deref(), listed),
        };
        let Some((db, race)) = catalog.and_then(|db| Some((db, db.race_by_id(self.race_id)?))) else {
            // Several maiden races can share their title.
            return listed.zip(venue).map_or(named, |(a, b)| a == b);
        };
        let fits = |r: &uma_brain::CatalogRaceCourse| {
            r.distance == *distance && r.surface == *surface && venue.is_none_or(|v| r.track.starts_with(v))
        };
        if !fits(race) || listed.is_some_and(|v| !race.track.starts_with(v)) {
            return false;
        }
        if named {
            return true;
        }
        let Some(day) = self.scope.turn.checked_sub(1) else { return false };
        if !race.turns.contains(&day) || row.is_none() || listed.or(venue).is_none()
            || title.is_some_and(|t| db.all_races().any(|r| r.id != race.id && race_title_matches(t, &r.name)))
        {
            return false;
        }
        // Never borrow the list's venue or grade to break a tie on the dialog.
        let candidates: Vec<_> = db.all_races().filter(|r| r.turns.contains(&day) && fits(r)).collect();
        candidates.len() == 1 || (venue.is_some()
            && title.is_some_and(|t| title_of_one(&normalize_text(t), &candidates) == Some(race.id)))
    }
}

impl VisionRaceController {
    /// Today's race is run whatever the setting for consecutive races says.
    pub(crate) fn runs_today(&self, game: &CommittedSnapshot) -> bool {
        self.runs_today.as_ref().is_some_and(|scope| scope.matches(game))
    }

    /// The player pressed 继续 after the stop. The next page shows the answer.
    pub(crate) fn consecutive_answered(&mut self) {
        self.answered.clone_from(&self.scope);
    }

    pub(super) fn observe_turn_page(&mut self, ctx: &mut ScenarioContext<'_>) {
        if ctx.mandatory_race() {
            self.runs_today = Some(RaceScope::from(ctx.game));
        }
        // Back in the lobby: the player closed the question with 取消.
        if self.answered.take().is_some_and(|scope| scope.matches(ctx.game)) {
            self.declined = true;
            ctx.skipped_optional_race_turn = true;
        }
    }

    pub(crate) fn active_entered_race(
        &self,
        game: &CommittedSnapshot,
    ) -> Option<(u32, Option<ObservedRaceGrade>)> {
        self.entered
            .as_ref()
            .filter(|entry| entry.scope.matches(game))
            .map(|entry| (entry.race_id, entry.grade))
    }

    /// The printed badge, or the catalog's grade when it was not read.
    pub(crate) fn entered_grade(&self, game: &CommittedSnapshot, catalog: Option<&GameCatalog>) -> Option<RaceGrade> {
        let (race_id, printed) = self.active_entered_race(game)?;
        match printed {
            Some(grade) => observed_grade(grade),
            None => catalog_grade(&catalog?.race_by_id(race_id)?.grade),
        }
    }

    /// The dialog that is checked against the title and the course is already answered.
    pub(crate) fn restore_entered_race(&mut self, game: &CommittedSnapshot, race_id: u32, grade: Option<ObservedRaceGrade>) {
        let scope = RaceScope::from(game);
        self.scope = Some(scope.clone());
        self.entered = Some(EnteredRace { scope, race_id, grade, title: String::new(), course: None, mandatory: false });
    }

    pub(super) fn entry_dispatched(&mut self, now_ms: u64) {
        self.last_enter_ms = Some(now_ms);
        self.entered = self.proposed_entry.take();
        self.confirming_entry = self.entered.is_some();
        self.style = paddock::StyleChange::default();
    }

    pub(super) fn reconcile_registration(
        &mut self,
        game: &CommittedSnapshot,
        modal: &RaceConfirmModal,
        paid_race: Option<bool>,
        catalog: Option<&GameCatalog>,
    ) -> ActionIntent {
        if modal.premium_currency || paid_race == Some(true) {
            return stop("paid_prompt");
        }
        // 继续 on the open question takes the race.
        if self.answered.take().is_some_and(|scope| scope.matches(game)) {
            self.runs_today = Some(RaceScope::from(game));
        }
        let allowed = if self.runs_today(game) { Some(true) } else { self.allow_consecutive };
        let matched_entry = self
            .entered
            .as_ref()
            .filter(|entry| self.confirming_entry && entry.scope.matches(game));
        let Some(entry) = matched_entry else {
            // The lobby asks this before any race is chosen, and it names none.
            let unnamed = modal.kind == RaceConfirmKind::ConsecutiveSummary
                && modal.displayed_title.is_none() && modal.streak.is_none_or(|n| n >= 3);
            if unnamed {
                let (button, reason) = match allowed {
                    Some(true) => (modal.proceed, "accept consecutive races"),
                    Some(false) => (modal.cancel, "decline optional consecutive race"),
                    None => return stop(CONSECUTIVE_UNDECIDED),
                };
                return button.map_or_else(|| wait("await race confirmation control"), |p| tap(p, reason));
            }
            // A tap meant for the lobby can land on the list that replaced it and
            // open this. Nothing is entered until it is accepted, so its title,
            // which is artwork and may stay unread, does not matter.
            let leave = || modal.cancel.map_or_else(
                || stop("race confirmation without an intended entry"),
                |p| tap(p, "leave a race confirmation that was not chosen"),
            );
            return if modal.kind != RaceConfirmKind::Registration {
                leave()
            } else if game.valid_turn().is_none() {
                // A session can start on this dialog, which shows no date.
                // The lobby behind it does, and picks the race again.
                modal.cancel.map_or_else(
                    || wait("await race confirmation control"),
                    |p| tap(p, "return to lobby for race turn"),
                )
            } else {
                leave()
            };
        };
        let identified = match modal.kind {
            RaceConfirmKind::ConsecutiveSummary => {
                // Only a dispatched selection in this run and turn can reach
                // this branch. A named warning must still match that race.
                modal.displayed_title.is_none() && modal.streak.is_none_or(|n| n >= 3)
            }
            // On a goal day the list offers no other race.
            RaceConfirmKind::Registration if entry.mandatory => true,
            _ => entry.matches_dialog(modal, catalog),
        };
        if !identified {
            return stop("race confirmation title unresolved or mismatched");
        }
        if modal.kind != RaceConfirmKind::Registration {
            match allowed {
                _ if entry.mandatory => {}
                Some(true) => {}
                Some(false) => {
                    return modal.cancel.map_or_else(
                        || stop("optional race warning has no verified cancel"),
                        |p| tap(p, "decline optional consecutive race"),
                    );
                }
                None => return stop(CONSECUTIVE_UNDECIDED),
            }
        }
        modal.proceed.map_or_else(
            || wait("await race confirmation control"),
            |p| tap(p, CONFIRM_REGISTRATION),
        )
    }

    pub(super) fn select_or_register(
        &mut self,
        list: &ObservedRaceList,
        card: &ObservedRaceCard,
        catalog_id: Option<u32>,
        paid_race: Option<bool>,
        ctx: &ScenarioContext<'_>,
        catalog: Option<&GameCatalog>,
    ) -> ActionIntent {
        let game = ctx.game;
        let now_ms = ctx.now_ms;
        let goal = list.is_race_day || card.is_goal;
        // The catalog lacks the races after a lost debut. Those of one day share
        // their title, so the course line and the selection tell them apart.
        let maiden = !goal && card.grade == Some(ObservedRaceGrade::Maiden);
        let catalog_id = catalog_id.or_else(|| maiden.then_some(900_000 + u32::from(game.turn)));
        let key = card_sig(card, game.turn, catalog);
        // The artwork title of the only race of the day may stay unreadable.
        if card.is_unavailable
            || (key.name.is_empty() && !(goal && card.surface.is_some() && card.distance_m.is_some()))
            || list.cards.iter().filter(|c| {
                // A goal day lists the goal race again as a locked ordinary one.
                c.is_goal == card.is_goal && card_sig(c, game.turn, catalog) == key
            }).count() != 1
        {
            return wait("await identifiable race card");
        }
        if !card.is_selected {
            self.list.pending_select = Some((key, now_ms));
            return tap(
                card.tap_center,
                if goal {
                    "select goal race"
                } else {
                    "select planned race"
                },
            );
        }
        // The confirmation dialog prints the title and is checked against it.
        let course = catalog_id.and_then(|id| catalog?.race_by_id(id));
        let title = course.map_or_else(|| normalize_text(&card.name_ocr), |course| course.name.clone());
        // The preview title is artwork too. For a card the course line named, or the
        // goal card of a race the catalog lacks, such as the finals, a different
        // reading says nothing and only another known race objects.
        let contradicted = list.selected_preview_name.as_ref().is_some_and(|preview| match course {
            None if maiden => false,
            None if !goal => !race_preview_matches(preview, &title),
            None if title.is_empty() || race_preview_matches(preview, &title) => false,
            _ => catalog.is_some_and(|db| {
                db.all_races().any(|r| r.name != title && race_title_matches(preview, &r.name))
            }),
        });
        if list.cards.iter().filter(|c| c.is_selected).count() != 1 || contradicted {
            return wait("await unique race selection");
        }
        if self.enter_cooling_down(now_ms) {
            return wait("await race entry transition");
        }
        let reason = if goal {
            "enter goal race"
        } else {
            "enter planned race"
        };
        let intent = register_race(catalog_id, list.enter_button, paid_race, reason);
        if let Some(race_id) = catalog_id.or_else(|| goal.then_some(900_000 + u32::from(game.turn)))
            && matches!(intent, ActionIntent::Tap { .. })
        {
            self.proposed_entry = Some(EnteredRace {
                scope: RaceScope::from(game),
                race_id,
                grade: card.grade,
                title,
                course: card.surface.clone().zip(card.distance_m)
                    .map(|(surface, distance)| (card.track_prefix.clone(), surface, distance)),
                mandatory: goal,
            });
        }
        intent
    }
}

#[cfg(test)]
#[path = "course_tests.rs"]
mod course_tests;

#[cfg(test)]
mod direct_tests {
    use super::*;
    use crate::StateCommitter;
    use crate::runtime_tests::proposal;
    use uma_core::{ScenarioKind, StateSource};

    #[test]
    fn unnamed_streak_follows_the_setting_before_and_after_a_race_is_chosen() {
        let mut game = StateCommitter::new("race", StateSource::Vision)
            .commit(proposal("streak"))
            .unwrap();
        let modal = RaceConfirmModal {
            premium_currency: false, course: None,
            kind: RaceConfirmKind::ConsecutiveSummary,
            displayed_title: None,
            streak: Some(3),
            proceed: Some((518, 836)),
            cancel: Some((202, 836)),
        };
        let mut ctl = VisionRaceController {
            proposed_entry: Some(EnteredRace {
                scope: RaceScope::from(&game),
                race_id: 1011,
                grade: Some(ObservedRaceGrade::G1),
                title: "安田纪念".into(), course: None,
                mandatory: false,
            }),
            allow_consecutive: Some(true),
            ..Default::default()
        };
        let stopped = |intent| matches!(intent, ActionIntent::Stop { .. });
        let accept = tap((518, 836), "accept consecutive races");
        assert_eq!(ctl.reconcile_registration(&game, &modal, None, None), accept);
        // The touch shines over the button for a moment. Nothing else is tapped.
        let covered = RaceConfirmModal { proceed: None, ..modal.clone() };
        assert_eq!(ctl.reconcile_registration(&game, &covered, None, None), wait("await race confirmation control"));
        ctl.note_dispatched(10, 200, &tap((361, 1082), "enter planned race"));
        assert!(stopped(ctl.reconcile_registration(&game, &modal, Some(true), None)));
        assert!(stopped(ctl.reconcile_registration(&game, &RaceConfirmModal {
            displayed_title: Some("全国杯".into()), ..modal.clone()
        }, None, None)));
        game.turn += 1;
        assert_eq!(ctl.reconcile_registration(&game, &modal, None, None), accept);
        game.turn -= 1;
        ctl.allow_consecutive = None;
        assert!(stopped(ctl.reconcile_registration(&game, &modal, None, None)));
        ctl.allow_consecutive = Some(true);
        assert_eq!(ctl.reconcile_registration(&game, &modal, None, None),
            tap((518, 836), "confirm race registration"));
        ctl.allow_consecutive = Some(false);
        let cancel = ctl.reconcile_registration(&game, &modal, None, None);
        assert_eq!(cancel, tap((202, 836), "decline optional consecutive race"));
        ctl.note_dispatched(11, 1500, &cancel);
        assert!(ctl.active_entered_race(&game).is_none());
        assert_eq!(ctl.reconcile_registration(&game, &modal, None, None), cancel);
    }

    #[test]
    fn unowned_registration_is_left_whatever_its_title_and_never_paid() {
        let mut p = proposal("race-confirm");
        p.scenario = ScenarioKind::Uaf;
        p.turn = 24;
        let game = StateCommitter::new("mumu-2", StateSource::Vision)
            .commit(p)
            .unwrap();
        let modal = RaceConfirmModal {
            premium_currency: false, course: None,
            kind: RaceConfirmKind::Registration,
            displayed_title: Some("皋月奖".into()),
            streak: None,
            proceed: Some((1558, 3550)),
            cancel: Some((607, 3552)),
        };
        // Nobody chose this race, so the dialog is left and never accepted.
        let leave = tap((607, 3552), "leave a race confirmation that was not chosen");
        assert_eq!(VisionRaceController::default().reconcile_registration(&game, &modal, None, None), leave);
        let closed = RaceConfirmModal { cancel: None, ..modal.clone() };
        assert!(matches!(VisionRaceController::default().reconcile_registration(&game, &closed, None, None), ActionIntent::Stop { .. }));

        // The title fades in after the buttons, or stays unread.
        let untitled = RaceConfirmModal { displayed_title: None, ..modal.clone() };
        assert_eq!(VisionRaceController::default().reconcile_registration(&game, &untitled, None, None), leave);

        // 宝塚纪念 was read as 宝家纪念. The printed course names the race.
        let course = (Some("阪神".to_owned()), "草地".to_owned(), 2200);
        let misread = RaceConfirmModal { displayed_title: Some("宝家纪念".into()), course: Some(course.clone()), ..modal.clone() };
        for (printed, confirmed) in [(Some(course), true), (Some((Some("京都".into()), "草地".into(), 2200)), false), (None, false)] {
            let mut ctl = VisionRaceController {
                proposed_entry: Some(EnteredRace {
                    scope: RaceScope::from(&game), race_id: 1012, grade: Some(ObservedRaceGrade::G1),
                    title: "宝塚纪念".into(), course: printed, mandatory: false,
                }),
                ..Default::default()
            };
            ctl.entry_dispatched(100);
            assert_eq!(matches!(ctl.reconcile_registration(&game, &misread, None, None), ActionIntent::Tap { .. }), confirmed);
        }

        // A session that starts on the dialog has not read a date yet.
        let mut undated = game.clone();
        (undated.turn, undated.validity) = (0, Some(Default::default()));
        assert_eq!(
            VisionRaceController::default().reconcile_registration(&undated, &modal, None, None),
            tap((607, 3552), "return to lobby for race turn")
        );

        // A paid prompt stops. Any other race nobody chose is left.
        let mut ctl_paid = VisionRaceController::default();
        assert!(matches!(
            ctl_paid.reconcile_registration(&game, &modal, Some(true), None),
            ActionIntent::Stop { .. }
        ));
        let mut wrong_title = modal.clone();
        wrong_title.displayed_title = Some("全国杯".into());
        assert_eq!(VisionRaceController::default().reconcile_registration(&game, &wrong_title, None, None), leave);
        let mut consec = modal.clone();
        consec.kind = RaceConfirmKind::ConsecutiveWarning;
        assert_eq!(VisionRaceController::default().reconcile_registration(&game, &consec, None, None), leave);
    }

    #[test]
    fn parenthetical_race_alias_matches_derby_without_conflating_seasons() {
        for obs in ["全国德比", "东京优骏", "全国德比东京优骏", "东京优骏（全国德比）"] {
            assert!(race_title_matches(obs, "东京优骏（全国德比）"), "{obs}");
            assert!(race_preview_matches(obs, "东京优骏（全国德比）"), "{obs}");
        }
        assert!(race_title_matches("天王奖（春）", "天王奖（春）"));
        assert!(!race_title_matches("天王奖", "天王奖（春）"));
        assert!(!race_title_matches("天王奖（秋）", "天王奖（春）"));
        assert!(!race_title_matches("春", "天王奖（春）"));
    }
}
