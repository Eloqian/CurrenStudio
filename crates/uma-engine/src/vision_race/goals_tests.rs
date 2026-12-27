use super::*;
use crate::runtime_tests::{proposal, screen};
use crate::vision_uaf_state::UafRaceResult;
use uma_core::{AppConfig, AptitudeProvenance, ObservedFullAptitudes, ScenarioKind};

fn shipped() -> &'static GameCatalog {
    static DB: std::sync::OnceLock<GameCatalog> = std::sync::OnceLock::new();
    DB.get_or_init(|| uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog)
}

struct Career {
    ctrl: VisionRaceController,
    tracker: VisionCareerTracker,
    aptitudes: AptitudeTracker,
    game: crate::CommittedSnapshot,
    cfg: AppConfig,
}

/// What a page decides: the race the turn goes to and the goal the list is searched for.
#[derive(Debug, PartialEq)]
struct Decided {
    race: Option<GoalRace>,
    owns: bool,
    objective: Option<PlaceGoal>,
}

impl Career {
    /// Turf, mile to long, front to end, all at A.
    fn new(trainee: i32, turn: u16) -> Self {
        let mut p = proposal("goals");
        (p.scenario, p.max_turn, p.turn) = (ScenarioKind::Uaf, 78, turn);
        let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
        let mut aptitudes = AptitudeTracker::default();
        aptitudes.record_visual(&game.identity, turn, None, AptitudeProvenance::VisualStatusPanel, ObservedFullAptitudes {
            surface: [Some(6), Some(1)], distance: [Some(1), Some(6), Some(6), Some(6)], strategy: [Some(6); 4],
        });
        let mut tracker = VisionCareerTracker::default();
        (tracker.uma_id, tracker.known_fans) = (Some(trainee), Some(30_000));
        Self { ctrl: Default::default(), tracker, aptitudes, game, cfg: AppConfig::default() }
    }

    /// Every turn from `from` to yesterday was trained.
    fn trained_since(&mut self, from: u16) {
        for turn in from..self.game.turn {
            self.tracker.uaf.history.non_race_turns |= 1 << (turn - 1);
        }
    }

    fn finish(&mut self, turn: u16, race: u32, rank: u8) {
        self.tracker.uaf.history.record_race(UafRaceResult { turn, entry: Some((race, None)), rank });
    }

    fn page(&mut self, scene: SceneId, controls: &ObservedControls) -> Decided {
        let page = screen(scene);
        let mut ctx = ScenarioContext::new(&self.game, &page, &self.cfg, 0);
        ctx.goal_fan_urgency = controls.goal_fan_urgency;
        ctx.planned_race_turns = uma_brain::resolve_planned_race_turns(&self.cfg.races, self.game.scenario, Some(shipped()));
        self.ctrl.bind_goals(&mut ctx, controls, &self.aptitudes, &self.tracker, Some(shipped()));
        Decided { race: ctx.goal_race, owns: ctx.race_owns_turn(), objective: self.ctrl.objective }
    }

    fn lobby(&mut self) -> Decided {
        self.page(SceneId::CultivationLobby, &ObservedControls::default())
    }

    fn count(&mut self) -> (u8, Option<u8>) {
        self.lobby();
        let open = self.ctrl.place_goal(&self.game).unwrap();
        (open.missing, open.done())
    }
}

const NONE: Decided = Decided { race: None, owns: false, objective: None };

#[test]
fn a_placing_goal_adds_its_race_to_a_dated_plan_and_stops_nothing() {
    // 玉藻十字 needs four finishes in the first three of a GⅢ or better by turn 49.
    let goal = shipped().trainee_goals(102101).unwrap().places[0];
    assert_eq!((goal.from, goal.deadline, goal.count), (30, 49, 4));
    let first = |plan: &[(u16, u32)]| (30..50).find(|&turn| {
        let mut career = Career::new(102101, turn);
        career.cfg.races.target_races_by_turn = plan.iter().copied().collect();
        career.trained_since(30);
        let decided = career.lobby();
        assert!(decided == NONE || decided == Decided { race: Some(GoalRace::Places), owns: true, objective: Some(goal) }, "{decided:?}");
        assert_eq!(career.ctrl.runs_today(&career.game), decided.owns, "the question about races in a row does not hold it up");
        decided.owns
    }).unwrap();
    // Three turns before the deadline would be too late for four races.
    let start = first(&[]);
    assert!((38..=44).contains(&start), "{start}");
    assert_eq!(first(&[(67, 1016)]), start, "a plan for later changes nothing");
}

#[test]
fn only_seen_finishes_of_the_window_count_and_an_unseen_turn_leaves_the_count_open() {
    let mut career = Career::new(102101, 38);
    career.trained_since(30);
    assert_eq!(career.count(), (4, Some(0)));
    career.finish(34, 1010, 3);
    assert_eq!(career.count(), (3, Some(1)));
    career.finish(35, 3033, 4); // The place is not good enough.
    career.finish(29, 3018, 1); // Before the window.
    assert_eq!(career.count(), (3, Some(1)));
    // A race whose badge and title were not read may have counted.
    career.tracker.uaf.history.record_race(UafRaceResult { turn: 36, entry: None, rank: 2 });
    assert_eq!(career.count(), (3, None));
    career.tracker.uaf.history.races.remove(&36);
    assert_eq!(career.count(), (3, None), "nobody saw turn 36");
    for turn in [31, 32, 33] {
        career.finish(turn, 0, 1);
        career.tracker.uaf.history.races.get_mut(&turn).unwrap().entry = Some((0, Some(ObservedRaceGrade::G2)));
    }
    assert_eq!(career.count().0, 0);
    assert_eq!(career.lobby(), NONE, "four finishes are enough");
    // Another trainee, or one the career no longer vouches for, has no such goal.
    career.tracker.uaf.career_doubted = true;
    career.lobby();
    assert!(career.ctrl.place_goal(&career.game).is_none());
}

#[test]
fn the_notice_of_the_game_overrules_the_history() {
    let mut career = Career::new(102101, 46);
    let mut notice = ObservedControls::default();
    notice.race.goal_places_missing = Some((2, 3));
    career.page(SceneId::SystemModal, &notice);
    assert_eq!(career.count(), (2, Some(2)), "nobody saw the turns before");
    // It names another place, so it speaks of another goal.
    notice.race.goal_places_missing = Some((1, 5));
    career.page(SceneId::SystemModal, &notice);
    assert_eq!(career.count(), (2, Some(2)));
    career.game.turn = 48;
    career.finish(47, 3067, 1);
    assert_eq!(career.count(), (1, None), "turn 46 was not seen");
    career.tracker.uaf.history.non_race_turns |= 1 << 45;
    assert_eq!(career.count(), (1, Some(3)));
}

/// 玉藻十字 on turn 47. Turns 30 to 45 were seen, and turn 46 had a notice and a counting race.
#[test]
fn a_finish_on_the_turn_of_the_notice_counts_when_the_history_agrees() {
    let count = |finishes: &[u16], printed| {
        let mut career = Career::new(102101, 46);
        career.trained_since(30);
        for &turn in finishes {
            career.finish(turn, 1010, 1);
        }
        let mut notice = ObservedControls::default();
        notice.race.goal_places_missing = Some((printed, 3));
        career.page(SceneId::SystemModal, &notice);
        career.game.turn = 47;
        career.finish(46, 1010, 1);
        (career.count(), career.lobby() == NONE)
    };
    assert_eq!(count(&[34, 36, 38], 1), ((0, Some(4)), true), "the notice stood before the race");
    assert_eq!(count(&[34, 36], 1).0, (1, None), "it stood after the race");
    // The game counts fewer finishes than the history, so nothing is taken off on trust.
    assert_eq!(count(&[34, 36, 38, 40], 1).0, (1, None));
    // A turn that nobody saw leaves the larger number.
    let mut career = Career::new(102101, 46);
    let mut notice = ObservedControls::default();
    notice.race.goal_places_missing = Some((1, 3));
    career.page(SceneId::SystemModal, &notice);
    career.game.turn = 47;
    career.finish(46, 1010, 1);
    assert_eq!(career.count(), (1, None));
}

/// An inheritance makes a reading old, but what suited her before still does.
#[test]
fn old_or_unread_grades_do_not_start_a_placing_goal_early() {
    for (trainee, from) in [(102101, 30), (106601, 43), (107601, 33), (108901, 25)] {
        let deadline = shipped().trainee_goals(trainee as u32).unwrap().places.iter().find(|goal| goal.runs_on(from)).unwrap().deadline;
        let first = |prepare: &dyn Fn(&mut AptitudeTracker, u16)| (from..=deadline).find(|&turn| {
            let mut career = Career::new(trainee, 12);
            prepare(&mut career.aptitudes, turn);
            career.game.turn = turn;
            career.trained_since(from);
            career.lobby().owns
        }).unwrap();
        let fresh = first(&|_, _| {});
        assert!(fresh > from, "{trainee}");
        assert_eq!(first(&|grades, turn| grades.note_scene(SceneId::Training, Some(turn))), fresh, "{trainee}");
        assert!(first(&|grades, _| grades.clear_on_handoff()) >= fresh, "{trainee}");
        // Dirt offers fewer days, and that is not forgotten either.
        let dirt_only = |grades: &mut AptitudeTracker| {
            let id = Career::new(trainee, 12).game.identity;
            grades.record_visual(&id, 12, None, AptitudeProvenance::VisualStatusPanel, ObservedFullAptitudes {
                surface: [Some(1), Some(6)], distance: [Some(1), Some(6), Some(6), Some(6)], strategy: [Some(6); 4],
            });
        };
        let few = first(&|grades, _| dirt_only(grades));
        assert!(few < fresh, "{trainee}");
        assert_eq!(first(&|grades, turn| { dirt_only(grades); grades.note_scene(SceneId::Training, Some(turn)) }), few, "{trainee}");
    }
}

#[test]
fn the_printed_fans_of_the_list_overrule_the_lobby() {
    // 待兼唐怀瑟 needs a GⅠ by turn 24, and its entry takes 1,000 fans.
    let mut career = Career::new(106201, 22);
    career.trained_since(13);
    career.tracker.known_fans = Some(1);
    assert_eq!(career.lobby(), Decided { race: Some(GoalRace::Fans), owns: true, objective: None });
    let list = |fans| ObservedControls {
        race_list: Some(ObservedRaceList {
            current_fans: Some(fans), goal_fans_remaining: Some(0), is_race_day: false, selected_preview_name: None, cards: Vec::new(),
            unread_card: false, enter_button: None, back_button: None, list_rect_px: None, scroll_strip_px: None,
        }),
        ..Default::default()
    };
    career.page(SceneId::RaceEntry, &list(700));
    career.ctrl.note_listed_deficit(Some(0), false);
    assert!(career.ctrl.goal_fans_due, "the goal line speaks for fan goals only");
    career.page(SceneId::RaceEntry, &list(1000));
    assert!(!career.ctrl.goal_fans_due);
    career.game.turn = 23;
    career.tracker.known_fans = Some(1700);
    assert_eq!(career.lobby().race, Some(GoalRace::Places));
    // Without a win only a maiden race is open.
    career.ctrl.first_win.record_known(&career.game.identity, true);
    assert_eq!(career.lobby().race, None);
}

#[test]
fn the_size_of_a_fan_deficit_decides_when_to_start() {
    // 重炮 needs 10,000 fans by turn 37.
    let start = |deficit: u32, plan: &[(u16, u32)], known: bool| (13..37).find(|&turn| {
        let mut career = Career::new(102401, turn);
        career.cfg.races.target_races_by_turn = plan.iter().copied().collect();
        if !known {
            career.aptitudes = AptitudeTracker::default();
        }
        career.page(SceneId::CultivationLobby, &ObservedControls { goal_fan_urgency: Some((37 - turn, deficit)), ..Default::default() }).owns
    });
    let large = start(9300, &[], true).unwrap();
    let small = start(500, &[], true).unwrap();
    assert!(large < 34 && large < small, "{large} {small}");
    assert_eq!(start(0, &[], true), None);
    // The planned race of turn 36 alone cannot bring 9,300 fans, so the free days before it help.
    assert!(start(9300, &[(35, 3034)], true).unwrap() < 34);
    // The last three turns would be too late for her without her grades too.
    assert!(start(9300, &[], false).unwrap() < 34);
}

#[test]
fn the_list_is_searched_for_a_suited_race_of_the_lowest_grade_that_counts() {
    let goal = shipped().trainee_goals(102101).unwrap().places[0];
    let card = |grade, surface, distance, y| ObservedRaceCard {
        name_ocr: format!("{y}"), grade: Some(grade), surface: Some("草地".into()), distance_m: Some(2000), distance_type: None,
        track_prefix: None, expected_fans: Some(y as u32), expected_points: None, aptitude_stars: 2, aptitude_marks: Some(2),
        surface_grade: Some(surface), distance_grade: Some(distance), is_selected: false, is_goal: false, is_reserved: false,
        is_unavailable: false, tap_center: (360, y),
    };
    let row = |id, card: &ObservedRaceCard| {
        let mut row = ScannedRaceEntry::read(card, 40, None);
        row.catalog_id = Some(id);
        row
    };
    let rows = [
        row(1, &card(ObservedRaceGrade::G1, 'A', 'A', 9000)), row(2, &card(ObservedRaceGrade::G3, 'A', 'B', 3900)),
        row(3, &card(ObservedRaceGrade::G3, 'A', 'C', 4100)), row(4, &card(ObservedRaceGrade::Op, 'A', 'A', 9500)),
    ];
    let pick = |rows: &[ScannedRaceEntry], plan: &[(u16, u32)], target: Option<u32>| {
        let mut cfg = RaceScheduleConfig { min_aptitude_grade: Some('A'), ..Default::default() };
        cfg.target_races_by_turn = plan.iter().copied().collect();
        let ctx = OfferContext {
            objective: Some(&goal), dated_target: target.and_then(|id| shipped().race_by_id(id)), current_fans: Some(90_000), ..Default::default()
        };
        choose_row(rows, &cfg, &ctx).map(|row| row.map(|row| row.catalog_id.expect("only a named race is entered")))
    };
    for plan in [&[][..], &[(60, 1016)]] {
        assert_eq!(pick(&rows, plan, None), Ok(Some(2)), "{plan:?}");
        assert_eq!(pick(&rows[2..], plan, None), Ok(Some(3)), "an unsuited race is better than none");
        assert_eq!(pick(&rows[3..], plan, None), Ok(None), "an OP race does not count");
    }
    // The race the player planned for today comes first.
    let planned = [row(1012, &card(ObservedRaceGrade::G1, 'A', 'A', 800)), row(2, &card(ObservedRaceGrade::G3, 'A', 'A', 3900))];
    assert_eq!(pick(&planned, &[(39, 1012)], Some(1012)), Ok(Some(1012)));
    // A race nobody can name is not entered. The career goes on, and the next day is tried.
    let unnamed = [ScannedRaceEntry::read(&card(ObservedRaceGrade::G3, 'A', 'A', 3900), 40, None)];
    for plan in [&[][..], &[(60, 1016)]] {
        assert_eq!(pick(&unnamed, plan, None), Ok(None), "{plan:?}");
    }
}
