//! Join observations to the active run before evaluating turn priorities.
use super::*;

pub(super) struct PendingFinish {
    owner: RaceScope,
    entry: Option<(u32, Option<ObservedRaceGrade>)>,
    rank: u8,
}

pub(super) fn course_surface(course: &uma_brain::CatalogRaceCourse) -> Option<uma_core::RaceSurface> {
    match course.surface.trim().to_ascii_lowercase().as_str() {
        "turf" | "草地" | "草" | "芝" => Some(uma_core::RaceSurface::Turf),
        "dirt" | "泥地" | "泥" | "ダート" => Some(uma_core::RaceSurface::Dirt),
        _ => None,
    }
}

/// Her surface and distance grades for a race, G=0 through S=7.
pub(crate) fn course_grades(
    aptitudes: &crate::vision_aptitudes::AptitudeTracker, course: &uma_brain::CatalogRaceCourse,
) -> (Option<u8>, Option<u8>) {
    let (grades, _, _) = aptitudes.project(course_surface(course), Some(course.distance));
    (grades.surface.map(|v| v as u8), grades.distance.map(|v| v as u8))
}

impl PendingFinish {
    fn result(&self) -> crate::vision_uaf_state::UafRaceResult {
        crate::vision_uaf_state::UafRaceResult {
            turn: self.owner.turn,
            entry: self.entry,
            rank: self.rank,
        }
    }
}

impl VisionRaceController {
    pub(crate) fn bind_dated_aptitudes(
        &self,
        ctx: &mut ScenarioContext<'_>,
        aptitudes: &crate::vision_aptitudes::AptitudeTracker,
        catalog: Option<&GameCatalog>,
    ) {
        if !matches!(
            ctx.screen.scene,
            SceneId::RaceEntry | SceneId::CultivationLobby | SceneId::Training
        ) || ctx.config.races.target_races_by_turn.is_empty()
            || (ctx.screen.scene != SceneId::RaceEntry
                && self.first_win.outstanding(&ctx.game.identity) == Some(true))
        {
            return;
        }
        if let (Some(db), Some(day)) = (catalog, ctx.game.turn.checked_sub(1))
            && let Some(id) = uma_brain::race_planner::scheduled_target(&ctx.config.races, db, day)
            && let Some(course) = db.race_by_id(id)
        {
            ctx.dated_race_aptitudes = course_grades(aptitudes, course);
        }
    }

    pub(crate) fn pending_uaf_finish(
        &self,
        game: &crate::CommittedSnapshot,
    ) -> Option<crate::vision_uaf_state::UafRaceResult> {
        self.pending_finish.as_ref()
            .filter(|p| game.scenario == uma_core::ScenarioKind::Uaf && p.owner.matches(game))
            .map(PendingFinish::result)
    }

    pub(crate) fn restore_uaf_race_history(
        &mut self,
        game: &crate::CommittedSnapshot,
        history: &crate::vision_uaf_state::VisionUafHistory,
    ) {
        for result in history.races.values() {
            self.first_win.record_result(&game.identity, result.turn, Some(result.rank));
        }
    }

    pub(crate) fn restore_uaf_finish(
        &mut self,
        game: &crate::CommittedSnapshot,
        result: crate::vision_uaf_state::UafRaceResult,
    ) {
        if game.turn == result.turn && game.scenario == uma_core::ScenarioKind::Uaf {
            self.pending_finish = Some(PendingFinish {
                owner: RaceScope::from(game),
                entry: result.entry,
                rank: result.rank,
            });
        }
    }

    /// A rank becomes final when the same career advances to a later observed turn.
    pub(crate) fn confirm_turn_change(
        &mut self, game: &crate::CommittedSnapshot,
    ) -> Option<crate::vision_uaf_state::UafRaceResult> {
        let turn = game.valid_turn()?;
        let finish = self.pending_finish.take_if(|p| !p.owner.matches(game))
            .filter(|p| p.owner.same_run(game) && p.owner.turn < turn)?;
        self.first_win.record_result(&game.identity, finish.owner.turn, Some(finish.rank));
        Some(finish.result())
    }

    pub(crate) fn observe_finish(
        &mut self, game: &crate::CommittedSnapshot, scene: SceneId, controls: &ObservedControls,
    ) -> Option<crate::vision_uaf_state::UafRaceResult> {
        game.valid_turn()?;
        // A rank overlay precedes the retry decision. An intervening replay
        // withdraws the reading. Only advancing the date accepts that finish.
        let accepted = self.confirm_turn_change(game);
        if scene == SceneId::RaceEntry {
            self.pending_finish = None;
        }
        if scene == SceneId::RaceResult
            && !controls.uaf.tournament_result.as_ref().is_some_and(|r| r.visible)
            && let Some(rank) = controls.race.finish_rank.filter(|r| (1..=18).contains(r))
        {
            self.pending_finish = Some(PendingFinish {
                owner: RaceScope::from(game),
                entry: self.active_entered_race(game)
                    .or_else(|| self.pending_finish.as_ref().and_then(|p| p.entry)),
                rank,
            });
        }
        accepted
    }

    pub(crate) fn bind_live(
        &mut self,
        ctx: &mut ScenarioContext<'_>,
        controls: &ObservedControls,
    ) -> Option<crate::vision_uaf_state::UafRaceResult> {
        let cfg = &ctx.config.races;
        self.follow_reservations = cfg.follow_reservations;
        self.allow_consecutive = cfg.allow_consecutive;
        self.confirmation.clone_from(&controls.race.confirmation);
        let game = ctx.game;
        let turn = game.valid_turn()?;
        let accepted = self.observe_finish(game, ctx.screen.scene, controls);
        if let Some(missing) = controls.race.first_win_missing {
            self.first_win.record_known(&game.identity, missing);
        }
        if matches!(
            ctx.screen.scene,
            SceneId::CultivationLobby | SceneId::Training
        )
        {
            self.observe_turn_page(ctx);
            // Without a win no other race is open and the career ends in the second
            // autumn, so this comes before the player's dates.
            if self.first_win.outstanding(&game.identity) == Some(true) {
                ctx.plan_today(turn - 1);
            }
        }
        accepted
    }
}

#[test]
fn uaf_rank_waits_for_date_change_and_retry_withdraws_previous_finish() {
    use crate::runtime_tests::{proposal, screen};
    use uma_core::ScenarioKind;
    let cfg = uma_core::AppConfig { ..Default::default() };
    let mut p = proposal("uaf-retry");
    p.turn = 16;
    p.scenario = ScenarioKind::Uaf;
    p.max_turn = 78;
    let mut game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
    let mut live = VisionRaceController::default();
    let mut show = |g: &crate::CommittedSnapshot, scene, rank| {
        let frame = screen(scene);
        let mut controls = ObservedControls::default();
        controls.race.finish_rank = rank;
        live.bind_live(&mut ScenarioContext::new(g, &frame, &cfg, 0), &controls)
    };
    assert!(show(&game, SceneId::RaceResult, Some(3)).is_none());
    assert!(show(&game, SceneId::RaceEntry, None).is_none());
    game.turn += 1;
    assert!(show(&game, SceneId::CultivationLobby, None).is_none());
    assert!(show(&game, SceneId::RaceResult, Some(5)).is_none());
    assert!(show(&game, SceneId::RaceEntry, None).is_none());
    assert!(show(&game, SceneId::RaceResult, Some(1)).is_none());
    game.turn += 1;
    let accepted = show(&game, SceneId::CultivationLobby, None).unwrap();
    assert_eq!((accepted.turn, accepted.rank, accepted.entry), (17, 1, None));
    assert!(show(&game, SceneId::CultivationLobby, None).is_none());
    assert!(show(&game, SceneId::RaceResult, Some(1)).is_none());
    game.identity.source_epoch.0 += 1;
    game.turn += 1;
    assert!(show(&game, SceneId::CultivationLobby, None).is_none());
}

#[test]
fn a_lost_debut_races_every_turn_until_the_first_win_and_keeps_the_plan() {
    use crate::runtime_tests::{proposal, screen};
    let mut cfg = uma_core::AppConfig::default();
    cfg.races.target_races_by_turn.insert(25, 1019);
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1019, turns: vec![25], ..Default::default()
    }]);
    let mut live = VisionRaceController::default();
    let mut state = crate::StateCommitter::new("test", uma_core::StateSource::Vision);
    let mut p = proposal("debut");
    p.turn = 12;
    let debut = state.commit(p.clone()).unwrap();
    let result = screen(SceneId::RaceResult);
    let mut controls = ObservedControls::default();
    controls.race.finish_rank = Some(2);
    live.bind_live(&mut ScenarioContext::new(&debut, &result, &cfg, 0), &controls);

    p.turn = 14;
    let today = state.commit(p).unwrap();
    let lobby = screen(SceneId::CultivationLobby);
    let mut ctx = ScenarioContext::new(&today, &lobby, &cfg, 1);
    ctx.planned_race_turns = uma_brain::resolve_planned_race_turns(&cfg.races, today.scenario, Some(&catalog));
    live.bind_live(&mut ctx, &ObservedControls::default());
    assert_eq!(live.first_win.outstanding(&today.identity), Some(true));
    assert_eq!(ctx.planned_race_turns, [13, 25]);
    let race = [crate::flow::TurnOption { train: 9, target: (460, 1129), visual_score: None, consumes: None }];
    ctx.flow_input.turn_options = &race;
    let mut router = ScenarioRouter::new(Default::default(), crate::Watchdog::new(10, 20, 30, 0));
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Tap { x: 460, y: 1129, .. }));
    // The list had no such race today: the turn is trained.
    ctx.skipped_optional_race_turn = true;
    assert!(!ctx.race_owns_turn());

    // The player won one by hand, which only the goal line shows.
    let mut won = ObservedControls::default();
    won.race.first_win_missing = Some(false);
    let mut ctx = ScenarioContext::new(&today, &lobby, &cfg, 2);
    ctx.planned_race_turns = vec![25];
    live.bind_live(&mut ctx, &won);
    assert_eq!((live.first_win.outstanding(&today.identity), ctx.planned_race_turns), (Some(false), vec![25]));
}

#[test]
fn lobby_skips_dated_race_when_known_trainee_aptitude_is_below_floor() {
    use crate::runtime_tests::{proposal, screen};
    use uma_core::{AptitudeProvenance, ObservedFullAptitudes, ScenarioKind};
    let mut cfg = uma_core::AppConfig::default();
    cfg.races.target_races_by_turn.insert(46, 1020);
    cfg.races.min_surface_aptitude_grade = Some('D');
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1020, name: "全国冠军杯".into(), grade: "GⅠ".into(), surface: "泥地".into(),
        distance: 1800, turns: vec![46], ..Default::default()
    }]);
    let mut p = proposal("dirt-skip");
    p.scenario = ScenarioKind::Uaf;
    p.turn = 47;
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
    let lobby = screen(SceneId::CultivationLobby);
    let live = VisionRaceController::default();
    let mut apt = crate::vision_aptitudes::AptitudeTracker::default();
    let run_check = |apt: &crate::vision_aptitudes::AptitudeTracker| {
        let mut ctx = ScenarioContext::new(&game, &lobby, &cfg, 0);
        ctx.planned_race_turns = vec![46];
        live.bind_dated_aptitudes(&mut ctx, apt, Some(&catalog));
        ctx.race_owns_turn()
    };
    assert!(run_check(&apt));
    apt.record_visual(&game.identity, 1, Some(101601), AptitudeProvenance::VisualStatusPanel, ObservedFullAptitudes {
        surface: [Some(6), Some(0)], distance: [Some(2), Some(5), Some(6), Some(6)], strategy: [Some(2), Some(6), Some(6), Some(2)],
    });
    assert!(!run_check(&apt));
    apt.record_visual(&game.identity, 1, Some(101601), AptitudeProvenance::VisualStatusPanel, ObservedFullAptitudes {
        surface: [Some(6), Some(3)], distance: [Some(2), Some(5), Some(6), Some(6)], strategy: [Some(2), Some(6), Some(6), Some(2)],
    });
    assert!(run_check(&apt));
}
