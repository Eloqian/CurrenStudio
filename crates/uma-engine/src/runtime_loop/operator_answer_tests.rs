//! 继续 after a stop that left something to the player.
use super::hub_tests::session;
use super::*;
use crate::flow::TurnOption;
use uma_vision::race_list_scan::{RaceConfirmKind, RaceConfirmModal};
use uma_vision::skill_scan::ScrollbarState;
use uma_vision::{ObservedEvolutionOption, ObservedSkillEvolution, VisionTurnObservation, evo_scan::EvolutionOptOut};

struct Play {
    svc: EngineService,
    dev: Arc<CountingDevice>,
    id: u64,
    _dir: ScratchDir,
}

impl Play {
    fn new(cfg: AppConfig) -> Self {
        let dir = ScratchDir::new();
        let (svc, dev) = session(cfg, &dir);
        Self { svc, dev, id: 0, _dir: dir }
    }

    /// Show one settled page. The tap it caused, or the reason it stopped for.
    fn show(&mut self, scene: SceneId, mut controls: ObservedControls) -> Result<Option<(i32, i32)>, String> {
        self.id += 1;
        if let Some((frame, _)) = &mut controls.race.confirmation {
            *frame = self.id;
        }
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        let before = self.dev.tap_points.lock().unwrap().len();
        self.svc.runtime_bridge().step_observation_with_hint(
            &frame(self.id), &mapper(), true, None, self.id * 3_000, Some((scene, None)),
        );
        match self.svc.snapshot().run_status {
            SessionRunStatus::Running => Ok(self.dev.tap_points.lock().unwrap().get(before).copied()),
            SessionRunStatus::Paused { reason, .. } => Err(reason),
            other => panic!("{other:?}"),
        }
    }

    /// A stop that is checked on several pictures first.
    fn show_until_stopped(&mut self, scene: SceneId, controls: &ObservedControls) -> String {
        (0..5).find_map(|_| match self.show(scene, controls.clone()) {
            Ok(None) => None,
            Ok(tap) => panic!("{tap:?}"),
            Err(reason) => Some(reason),
        }).expect("no stop")
    }

    fn go_on(&self) {
        self.svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    }
}

fn lobby(turn: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn), vital_pct: Some(60.), skill_pt: Some(300), ..Default::default()
        }),
        illness: Some(false),
        skill_open: Some((4, 4)),
        training_entry: Some((10, 20)),
        turn_options: vec![TurnOption { train: 9, target: (12, 12), visual_score: None, consumes: None }],
        ..Default::default()
    }
}

const STOP: &str = crate::scenarios::STOP_BEFORE_SKILLS;

fn by_hand() -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.prep.stop_before_skills = true;
    cfg
}

fn shop(staged: bool) -> ObservedControls {
    let shop = uma_vision::ObservedSkillShop {
        skill_pt: Some(300), cards: vec![], confirm_tap: staged.then_some((7, 18)), reset_tap: None, status_tap: None,
        back_tap: Some((2, 18)), list_rect_px: None, scrollbar: Default::default(),
        scroll_strip: uma_vision::AnchoredRegion { corners: [0.9, 0.3, 0.95, 0.8], zone: uma_core::AnchorZone::Scale },
    };
    ObservedControls { skill_shop: Some(shop), ..Default::default() }
}

#[test]
fn a_skill_visit_by_hand_is_over_once_the_player_goes_on() {
    // No skill is named: the player needs no list.
    let mut play = Play::new(by_hand());
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(30)), Ok(Some((10, 20))));
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Err(STOP.into()));
    play.go_on();
    for turn in [31, 32, 54] {
        assert_eq!(play.show(SceneId::CultivationLobby, lobby(turn)), Ok(Some((10, 20))), "turn {turn}");
    }
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(55)), Err(STOP.into()));
}

#[test]
fn the_shop_is_left_for_the_player_unless_the_cart_is_full() {
    let mut play = Play::new(by_hand());
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Err(STOP.into()));
    play.go_on();
    assert_eq!(play.show(SceneId::SkillPurchase, shop(true)), Err(STOP.into()));
    play.go_on();
    assert_eq!(play.show(SceneId::SkillPurchase, shop(false)), Ok(Some((2, 18))));
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Ok(Some((10, 20))));
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(32)), Ok(Some((10, 20))));
}

#[test]
fn the_question_about_the_cart_is_left_and_the_notice_after_it_is_closed() {
    let mut play = Play::new(by_hand());
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Err(STOP.into()));
    play.go_on();
    let question = ObservedControls {
        skill_modal: Some(crate::vision_skill_shop::SkillModal::Checkout { before: 300, after: 140, labels: vec![] }), dismiss_notice: Some((3, 18)), ..Default::default()
    };
    assert_eq!(play.show(SceneId::SkillPurchase, question), Err(STOP.into()));
    play.go_on();
    let learned = ObservedControls { skill_acquired_close: Some((5, 17)), ..Default::default() };
    assert_eq!(play.show(SceneId::SkillPurchase, learned), Ok(Some((5, 17))));
    assert_eq!(play.show(SceneId::SkillPurchase, shop(false)), Ok(Some((2, 18))));
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Ok(Some((10, 20))));
}

#[test]
fn the_race_of_the_day_is_run_after_a_visit_by_hand() {
    let mut play = Play::new(by_hand());
    let mut today = lobby(31);
    today.goal_race = true;
    assert_eq!(play.show(SceneId::CultivationLobby, today), Err(STOP.into()));
    play.go_on();
    // Back from the shop the race is no longer announced.
    assert_eq!(play.show(SceneId::CultivationLobby, lobby(31)), Ok(Some((12, 12))));
}

#[test]
fn the_end_pages_stop_once_each() {
    let mut play = Play::new(by_hand());
    let hub = ObservedControls { skill_open: Some((4, 4)), continue_button: Some((8, 8)), ..Default::default() };
    let question = ObservedControls {
        career_completion: Some((9, 9)), dismiss_notice: Some((3, 9)), ..Default::default()
    };
    let picker = |checked| ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution {
            options: vec![ObservedEvolutionOption { label: "饿狼獠牙".into(), checked: false, target: (3, 5) }],
            opt_outs: vec![EvolutionOptOut { after: "饿狼獠牙".into(), checked, target: (3, 7) }],
            scrollbar: ScrollbarState::NoBar, confirm_tap: checked.then_some((8, 11)), ..Default::default()
        }),
        ..Default::default()
    };
    play.svc.attach_catalog(Arc::new(uma_brain::GameCatalog::from_parts(vec![], vec![uma_brain::CatalogSkill {
        id: 101601211, name: "饿狼獠牙".into(), group_id: 10160121, rarity: 6, rate: 1, grade: 633, cost: 0,
        display_order: 0, category: 1,
    }])));
    play.show(SceneId::CultivationLobby, lobby(78)).unwrap_err();
    play.go_on();
    play.show(SceneId::CultivationLobby, lobby(78)).unwrap();
    assert_eq!(play.show(SceneId::SkillPurchase, hub.clone()), Err(STOP.into()));
    play.go_on();
    assert_eq!(play.show(SceneId::SkillPurchase, hub), Ok(Some((8, 8))));
    // Neither page of the end is drawn yet.
    assert_eq!(play.show(SceneId::SkillPurchase, ObservedControls::default()), Ok(None));
    assert_eq!(play.show(SceneId::SkillPurchase, question), Ok(Some((9, 9))));
    assert_eq!(play.show(SceneId::SkillEvolution, picker(true)), Err(STOP.into()));
    play.go_on();
    assert_eq!(play.show(SceneId::SkillEvolution, picker(true)), Ok(Some((8, 11))), "the tick of the player stays");
}

fn question() -> ObservedControls {
    let mut controls = ObservedControls::default();
    controls.race.confirmation = Some((0, RaceConfirmModal {
        premium_currency: false, course: None, kind: RaceConfirmKind::ConsecutiveSummary, displayed_title: None,
        streak: Some(3), proceed: Some((9, 14)), cancel: Some((3, 14)),
    }));
    controls
}

fn planned() -> ObservedControls {
    let mut today = lobby(37);
    today.skill_open = None;
    today
}

fn asking(allowed: Option<bool>) -> Play {
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(36, 1019);
    cfg.races.allow_consecutive = allowed;
    let play = Play::new(cfg);
    let mut catalog = uma_brain::GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1019, name: "alpha".into(), turns: vec![36], grade: "G1".into(), ..Default::default()
    }]);
    play.svc.attach_catalog(Arc::new(catalog));
    play.svc.set_run_status(SessionRunStatus::Running);
    play
}

#[test]
fn a_third_race_in_a_row_waits_for_the_player_and_takes_the_answer() {
    for accepted in [true, false] {
        let mut play = asking(None);
        assert_eq!(play.show(SceneId::CultivationLobby, planned()), Ok(Some((12, 12))));
        assert_eq!(play.show_until_stopped(SceneId::RaceEntry, &question()), crate::vision_race::CONSECUTIVE_UNDECIDED);
        play.go_on();
        if accepted {
            // 继续 with the question still open.
            assert_eq!(play.show(SceneId::RaceEntry, question()), Ok(Some((9, 14))));
            assert_eq!(play.show(SceneId::CultivationLobby, planned()), Ok(Some((12, 12))), "the lobby under the closing question");
            assert_eq!(play.show(SceneId::RaceEntry, question()), Ok(Some((9, 14))));
        } else {
            // The player closed it with 取消.
            assert_eq!(play.show(SceneId::CultivationLobby, planned()), Ok(Some((10, 20))));
        }
    }
}

#[test]
fn a_goal_race_is_run_whatever_the_setting_says() {
    for allowed in [None, Some(false), Some(true)] {
        let mut play = asking(allowed);
        let mut today = planned();
        today.goal_race = true;
        assert_eq!(play.show(SceneId::CultivationLobby, today), Ok(Some((12, 12))));
        assert_eq!(play.show(SceneId::RaceEntry, question()), Ok(Some((9, 14))), "{allowed:?}");
    }
    let mut play = asking(Some(false));
    assert_eq!(play.show(SceneId::CultivationLobby, planned()), Ok(Some((12, 12))));
    assert_eq!(play.show(SceneId::RaceEntry, question()), Ok(Some((3, 14))));
    assert_eq!(play.show(SceneId::CultivationLobby, planned()), Ok(Some((10, 20))));
}
