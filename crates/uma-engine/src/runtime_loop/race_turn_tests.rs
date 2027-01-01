//! Walk whole race turns through the frame loop, from the lobby to the next date.
use super::hub_tests::session;
use super::*;
use crate::flow::TurnOption;
use uma_brain::{CatalogRaceCourse, GameCatalog};
use uma_vision::race_list_scan::{RaceConfirmKind, RaceConfirmModal};
use uma_vision::{ObservedPaddock, ObservedRaceCard, ObservedRaceGrade, ObservedRaceList};

#[path = "alarm_tests.rs"]
mod alarm_tests;

/// Well separated points, so no tap repeats the previous one.
fn at(n: i32) -> (i32, i32) {
    (n * 30, n * 60)
}

struct Walk {
    svc: EngineService,
    dev: Arc<CountingDevice>,
    id: u64,
    dir: ScratchDir,
}

impl Walk {
    fn new(cfg: AppConfig) -> Self {
        let dir = ScratchDir::new();
        let (svc, dev) = session(cfg, &dir);
        let mut catalog = GameCatalog::default();
        catalog.set_races_for_test(vec![CatalogRaceCourse {
            id: 1019, name: "alpha".into(), distance: 1600, surface: "草地".into(),
            turns: vec![36], grade: "G1".into(), ..Default::default()
        }]);
        svc.attach_catalog(Arc::new(catalog));
        svc.set_vision_checkpoint_dir(&dir.0);
        svc.set_run_status(SessionRunStatus::Running);
        Self { svc, dev, id: 0, dir }
    }

    /// Show one settled page and return the input it caused.
    fn show(&mut self, scene: SceneId, mut controls: ObservedControls) -> Option<(i32, i32)> {
        // Leave clear margin past ENTER_COOLDOWN_MS even when dispatch mixes in slow CI wall-clock time.
        self.id += if controls.race.confirmation.is_some() { 5 } else { 1 };
        if let Some((frame, _)) = &mut controls.race.confirmation {
            *frame = self.id;
        }
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        // Rows that differ, so a list that stands still can be told from one that moved.
        let bytes = (0..960_u32).flat_map(|y| [((y * y * 173 + y * 31) % 251) as u8; 540 * 4]).collect();
        let frame = Frame {
            width: 540, height: 960, bytes, captured_at_ms: self.id * 1_000, ..frame(self.id)
        };
        let before = self.dev.tap_points.lock().unwrap().len();
        self.svc.runtime_bridge().step_observation_with_hint(
            &frame, &ViewportMapper::from_size(540, 960).unwrap(), true, None, self.id * 1_000, Some((scene, None)),
        );
        let snap = self.svc.snapshot();
        assert_eq!(snap.run_status, SessionRunStatus::Running, "{:?}", snap.latest_flow_intent);
        let taps = self.dev.tap_points.lock().unwrap();
        assert!(taps.len() <= before + 1);
        taps.get(before).copied()
    }

    fn paddock(&mut self) {
        let paddock = ObservedControls {
            paddock: Some(ObservedPaddock::PaddockView {
                current_style: uma_core::RunningStyle::Front, front_runners: None, change_button: at(1),
            }),
            paddock_navigation: Some(crate::vision_race::PaddockNavigation::ViewResults(at(8))),
            ..Default::default()
        };
        assert_eq!(self.show(SceneId::RaceEntry, paddock), Some(at(8)));
    }

    /// From the confirmation to the lobby of the next date.
    fn finish(&mut self, turn: u16, rank: u8) {
        assert_eq!(self.show(SceneId::RaceEntry, confirmation()), Some(at(7)));
        self.paddock();
        let mut result = ObservedControls { continue_button: Some(at(9)), ..Default::default() };
        result.race.finish_rank = Some(rank);
        assert_eq!(self.show(SceneId::RaceResult, result), Some(at(9)));
        assert!(self.svc.runtime.lock().unwrap().vision_tracker.uaf.history.races.is_empty());
        let mut next = lobby(turn + 1);
        next.training_entry = Some(at(10));
        assert_eq!(self.show(SceneId::CultivationLobby, next.clone()), Some(at(10)));
        self.show(SceneId::CultivationLobby, next);
        let rt = self.svc.runtime.lock().unwrap();
        let history = &rt.vision_tracker.uaf.history;
        assert_eq!(history.races.values().map(|r| (r.turn, r.rank)).collect::<Vec<_>>(), [(turn, rank)]);
        assert_eq!(history.last_turn_not_train, Some(true));
        assert_eq!(history.non_race_turns, 0);
        assert!(history.pending_action.is_none());
    }
}

fn lobby(turn: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation {
            turn: Some(turn), vital_pct: Some(60.), ..Default::default()
        }),
        illness: Some(false),
        ..Default::default()
    }
}

/// The deck and the trainee details are unread, and both could be opened.
fn race_lobby(turn: u16) -> ObservedControls {
    let mut controls = lobby(turn);
    controls.career_menu_button = Some(at(2));
    controls.uaf.lobby = Some(uma_vision::UafLobbyObservation {
        ability_button: Some(at(3)), sport_overview_button: Some(at(4)), ..Default::default()
    });
    controls.turn_options.push(TurnOption { train: 9, target: at(5), visual_score: None, consumes: None });
    controls
}

fn race_list(goal: bool, selected: bool) -> ObservedControls {
    ObservedControls {
        paid_race: Some(false),
        race_list: Some(ObservedRaceList {
            current_fans: Some(5_000), goal_fans_remaining: None, is_race_day: goal,
            selected_preview_name: None, enter_button: Some(at(6)), back_button: Some(at(11)),
            unread_card: false, list_rect_px: None, scroll_strip_px: None,
            cards: vec![ObservedRaceCard {
                name_ocr: "alpha".into(), grade: Some(ObservedRaceGrade::G1), surface: Some("草地".into()),
                distance_m: Some(1600), distance_type: None, track_prefix: None, expected_fans: Some(3_000),
                aptitude_stars: 2, aptitude_marks: Some(2), surface_grade: None, distance_grade: None,
                expected_points: None, is_selected: selected, is_goal: goal, is_reserved: false,
                is_unavailable: false, tap_center: at(12),
            }],
        }),
        ..Default::default()
    }
}

fn confirmation() -> ObservedControls {
    let mut controls = ObservedControls::default();
    controls.race.confirmation = Some((0, RaceConfirmModal {
        premium_currency: false, course: None, kind: RaceConfirmKind::Registration, displayed_title: Some("alpha".into()),
        streak: None, proceed: Some(at(7)), cancel: Some(at(13)),
    }));
    controls
}

fn requested() -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(36, 1019);
    cfg
}

#[test]
fn viewing_results_advances_once_on_a_new_moving_picture_unless_the_page_has_changed() {
    for case in ["movie", "loading", "late", "pause", "retry", "result", "modal"] {
        let mut walk = Walk::new(requested());
        walk.show(SceneId::CultivationLobby, race_lobby(37));
        walk.paddock();
        let before = walk.dev.taps.load(Ordering::Relaxed);
        let svc = &walk.svc;
        svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
        let at = walk.id * 1_000;
        let show = |id, offset, hint| {
            let f = Frame {
                width: 540, height: 960, bytes: vec![128; 540 * 960 * 4].into(),
                captured_at_ms: at + offset, ..frame(id)
            };
            if case == "loading" {
                let mut rt = svc.runtime.lock().unwrap();
                let boxes = if offset <= 500 {
                    rt.universal_loading = true;
                    vec![uma_vision::OcrTextBox {
                        text: "连接中".into(), confidence: 0.99,
                        rect_px: uma_core::StageRect { x: 240, y: 450, width: 60, height: 30 },
                    }]
                } else { Vec::new() };
                rt.cached_ocr_frame = Some((f.clone(), Arc::new(boxes)));
            }
            svc.runtime_bridge().step_observation_with_hint(
                &f, &ViewportMapper::from_size(540, 960).unwrap(), false, None, at + offset, Some((hint, None)),
            );
        };
        show(walk.id + 1, 200, SceneId::Unknown);
        assert_eq!(walk.dev.taps.load(Ordering::Relaxed), before);
        if case == "pause" {
            svc.set_run_status(SessionRunStatus::paused("paused"));
            svc.try_set_run_status(SessionRunStatus::Running).unwrap();
        }
        let hint = match case {
            "retry" => SceneId::AlarmPrompt,
            "result" => SceneId::RaceResult,
            "modal" => SceneId::SystemModal,
            _ => SceneId::Unknown,
        };
        let offset = if case == "late" { 1_500 } else { 500 };
        show(walk.id + 2, offset, hint);
        if case == "loading" { assert_eq!(walk.dev.taps.load(Ordering::Relaxed), before); }
        show(walk.id + 3, offset + 100, SceneId::Unknown);
        show(walk.id + 4, offset + 200, SceneId::Unknown);
        let advance = matches!(case, "movie" | "loading");
        assert_eq!(walk.dev.taps.load(Ordering::Relaxed), before + usize::from(advance), "{case}");
        if advance {
            assert_eq!(walk.dev.tap_points.lock().unwrap().last(), Some(&(270, 192)));
        }
    }
}

#[test]
fn the_debut_runs_from_the_lobby_to_the_next_turn_without_a_training_reading() {
    let mut walk = Walk::new(AppConfig::default());
    let mut announced = race_lobby(12);
    announced.goal_race = true;
    announced.turn_options.clear();
    assert_eq!(walk.show(SceneId::CultivationLobby, announced), None);
    // The announcement holds for the turn once it has been read.
    assert_eq!(walk.show(SceneId::CultivationLobby, race_lobby(12)), Some(at(5)));
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(true, true)), Some(at(6)));
    walk.finish(12, 1);
}

#[test]
fn a_confirmed_registration_is_on_disk_with_its_tap() {
    let mut walk = Walk::new(AppConfig::default());
    let mut today = race_lobby(12);
    today.goal_race = true;
    today.hud_turn.as_mut().unwrap().five_status = [Some(200); 5];
    assert_eq!(walk.show(SceneId::CultivationLobby, today), Some(at(5)));
    walk.svc.runtime.lock().unwrap().vision_tracker.uma_id = Some(101601);
    let file = walk.dir.0.join("vision_career_checkpoint.json");
    let action = || {
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        saved["uaf_history"]["pending_action"].clone()
    };
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(true, true)), Some(at(6)));
    assert!(action().is_null(), "the list can still be left");
    assert_eq!(walk.show(SceneId::RaceEntry, confirmation()), Some(at(7)));
    assert_eq!(action(), serde_json::json!({"turn1": 12, "kind": "registered_race"}));
}

#[test]
fn a_requested_race_runs_from_the_lobby_to_the_next_turn() {
    let mut walk = Walk::new(requested());
    assert_eq!(walk.show(SceneId::CultivationLobby, race_lobby(37)), Some(at(5)));
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(false, false)), Some(at(12)));
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(false, true)), Some(at(6)));
    walk.finish(37, 2);
}

/// The lobby does not print the count, so the first free day opens the list for it.
#[test]
fn missing_fans_are_raced_for_until_the_list_shows_the_target() {
    for target in [4_000, 9_000] {
        let mut cfg = AppConfig::default();
        cfg.races.enable_fan_farming = true;
        cfg.races.target_fans = target;
        let mut walk = Walk::new(cfg);
        let day = |turn| ObservedControls {
            training_entry: Some(at(i32::from(turn) - 27)), turn_options: race_lobby(turn).turn_options, ..lobby(turn)
        };
        assert_eq!(walk.show(SceneId::CultivationLobby, day(37)), Some(at(5)));
        // The whole list is read before the race with the most fans is chosen.
        let mut page = race_list(false, false);
        page.race_list.as_mut().unwrap().list_rect_px = Some(uma_core::StageRect { x: 32, y: 530, width: 476, height: 230 });
        let mut settled = || (0..10).find_map(|_| walk.show(SceneId::RaceEntry, page.clone()));
        if target == 9_000 {
            assert_eq!(settled(), Some(at(12)));
            assert_eq!(walk.show(SceneId::RaceEntry, race_list(false, true)), Some(at(6)));
            continue;
        }
        // 5,000 fans are enough: the turn is trained, and the list stays closed from now on.
        assert_eq!(settled(), Some(at(11)));
        assert_eq!(walk.show(SceneId::CultivationLobby, day(37)), Some(at(10)));
        let next = (0..4).find_map(|_| walk.show(SceneId::CultivationLobby, day(38)));
        assert_eq!(next, Some(at(11)));
    }
}

#[test]
fn an_unknown_cost_never_enters_or_confirms() {
    for (cfg, turn, goal) in [(AppConfig::default(), 12, true), (requested(), 37, false)] {
        let mut walk = Walk::new(cfg);
        let mut start = race_lobby(turn);
        start.goal_race = goal;
        assert_eq!(walk.show(SceneId::CultivationLobby, start), Some(at(5)));
        let mut list = race_list(goal, true);
        list.paid_race = None;
        for _ in 0..3 {
            assert_eq!(walk.show(SceneId::RaceEntry, list.clone()), None);
        }
        for _ in 0..3 {
            // Leaving the dialog is all that may happen to it.
            assert!(walk.show(SceneId::RaceEntry, confirmation()).is_none_or(|p| p == at(13)));
        }
    }
}

#[test]
fn a_race_list_nobody_asked_for_goes_back_to_the_lobby() {
    let mut walk = Walk::new(AppConfig::default());
    let mut today = lobby(37);
    today.training_entry = Some(at(10));
    assert_eq!(walk.show(SceneId::CultivationLobby, today), Some(at(10)));
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(false, true)), Some(at(11)));
}

#[test]
fn the_tournament_opens_without_a_training_reading() {
    let mut walk = Walk::new(AppConfig::default());
    let mut today = race_lobby(24);
    today.turn_options.clear();
    today.uaf.tournament_open = Some(at(14));
    assert_eq!(walk.show(SceneId::CultivationLobby, today), Some(at(14)));
}

/// A tap meant for the lobby can land on the list and open this dialog. Its title
/// is artwork and may never be read.
#[test]
fn a_race_dialog_nobody_chose_is_left_without_its_title() {
    let mut walk = Walk::new(AppConfig::default());
    let mut today = race_lobby(12);
    today.goal_race = true;
    assert_eq!(walk.show(SceneId::CultivationLobby, today), Some(at(5)));
    let mut stray = confirmation();
    stray.race.confirmation.as_mut().unwrap().1.displayed_title = None;
    assert_eq!(walk.show(SceneId::RaceEntry, stray), Some(at(13)));
    assert_eq!(walk.show(SceneId::RaceEntry, race_list(true, true)), Some(at(6)));
    walk.finish(12, 1);
}

/// Painted buttons, read through the layout the app ships.
#[test]
fn a_compulsory_race_day_is_known_by_its_two_buttons() {
    use crate::vision_prep::tests::{b, mk};
    const W: u32 = 720;
    const H: u32 = 1280;
    let refs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let (skills, race, low) = ([0.125, 0.846, 0.455, 0.888], [0.6, 0.86, 0.8, 0.889], [0.65, 0.89, 0.875, 0.925]);
    let page = |buttons: &[(&str, [f64; 4])], date: &str, countdown: &str| {
        let mut paint = Vec::new();
        let half = if countdown.len() == 1 { 0.018 } else { 0.04 };
        let mut boxes = vec![b(date, [0.23, 0.036, 0.45, 0.052], W, H), b(countdown, [0.08 - half, 0.06, 0.08 + half, 0.09], W, H)];
        // The mark stands still at a confidence just short of the limit.
        boxes[1].confidence = if countdown == "比赛日" { 0.86 } else { 0.99 };
        for &(name, [left, top, right, bottom]) in buttons {
            let color = if name == "技能" { [0, 170, 200, 255] } else { [230, 60, 140, 255] };
            paint.extend([([left, top, right, bottom], color), ([left, top, left + 0.03, bottom], [255; 4])]);
            let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
            boxes.push(b(name, [x - 0.045, y - 0.01, x + 0.045, y + 0.01], W, H));
        }
        (mk(W, H, &paint), boxes)
    };
    let both = [("技能", skills), ("赛事", race)];
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    for (buttons, date, countdown, turn, race_day) in [
        (&both[..], "初级 出道前", "比赛日", Some(12), true),
        (&both[..], "经典级 4月上半月", "比赛日", Some(31), true),
        // A number contradicts the buttons, which can come in before the date.
        (&both[..], "初级 出道前", "1", Some(11), false),
        // One button alone, or the race button of any other day, proves nothing.
        (&both[..1], "初级 出道前", "比赛日", None, false),
        (&both[1..], "初级 出道前", "比赛日", None, false),
        (&[("技能", skills), ("赛事", low)][..], "经典级 4月上半月", "比赛日", Some(31), false),
    ] {
        let dir = ScratchDir::new();
        let (svc, dev) = session(AppConfig::default(), &dir);
        let observe = crate::DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&svc);
        let (frame, boxes) = page(buttons, date, countdown);
        svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let seen = observe(&frame, &mapper, true, SceneId::CultivationLobby);
        assert_eq!((seen.hud_turn.unwrap().turn, seen.goal_race), (turn, race_day), "{date} {countdown}");
        if !race_day {
            continue;
        }
        svc.set_frame_observer(Some(observe));
        svc.runtime_bridge().step_observation_with_hint(
            &frame, &mapper, true, None, 1_000, Some((SceneId::CultivationLobby, None)),
        );
        assert_eq!(*dev.tap_points.lock().unwrap(), [(504, 1120)], "{:?}", svc.snapshot().latest_flow_intent);
    }
}
