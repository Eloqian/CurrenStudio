use super::opt_tests::{bar_shop, blank_frame, card, vision_game};
use super::*;
use crate::{ObservedControls, ScenarioContext, ScenarioRouter, Watchdog};

use uma_brain::CatalogSkill;
use uma_core::{AppConfig, AptitudeProvenance, ObservedFullAptitudes};
use uma_vision::ObservedScrollbar;

const GRADES: ObservedFullAptitudes = ObservedFullAptitudes {
    surface: [Some(7), Some(1)],
    distance: [Some(5), Some(4), Some(3), Some(2)],
    strategy: [Some(6), Some(0), Some(7), Some(5)],
};
const STATUS: TraineeStatus = TraineeStatus {
    grades: GRADES,
    five_status: [Some(1600), Some(850), Some(1300), Some(900), Some(1000)],
    mood: Some(5),
    close_button: Some((40, 130)),
};
const SHOP: SceneId = SceneId::SkillPurchase;
const NAME: &str = "圆弧艺术家";


fn skill(id: u32, name: &str) -> CatalogSkill {
    CatalogSkill {
        id,
        name: name.into(),
        group_id: (id / 10) as i32,
        rarity: 2,
        rate: 2,
        grade: 508,
        cost: 170,
        display_order: id as i32,
        category: 0,
    }
}

fn catalog(skills: Vec<CatalogSkill>) -> GameCatalog {
    GameCatalog::from_parts(vec![], skills)
}

fn page(staged: bool) -> ObservedControls {
    let row = if staged {
        card(NAME, Some(100), SkillPlusState::Disabled)
    } else {
        card(NAME, Some(100), SkillPlusState::Available)
    };
    let mut shop = bar_shop(
        if staged { 200 } else { 300 },
        vec![row],
        ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() },
        staged.then_some((40, 120)),
    );
    shop.status_tap = Some((80, 15));
    ObservedControls { skill_shop: Some(shop), ..Default::default() }
}

fn modal() -> ObservedControls {
    ObservedControls {
        skill_modal: Some(SkillModal::Checkout { before: 300, after: 200, labels: vec![NAME.into()] }),
        continue_button: Some((70, 145)),
        dismiss_notice: Some((20, 145)),
        ..Default::default()
    }
}

struct Visit {
    shop: VisionSkillShopController,
    tracker: AptitudeTracker,
    gate: AptitudePeekGate,
    router: ScenarioRouter,
    game: CommittedSnapshot,
    config: AppConfig,
    track: ShopContext,
    catalog: GameCatalog,
}

impl Visit {
    fn new() -> Self {
        let mut config = AppConfig::default();
        config.skill_prefs.must_buy_skill_ids = vec![200351];
        let mut track = ShopContext::breeding_fixture();
        track.visit_phase = SkillVisitPhase::PostCareer;
        let mut game = vision_game(300);
        game.turn = 60;
        game.five_status = [1600, 850, 1300, 900, 1000];
        game.mood = 5;
        Self {
            shop: Default::default(),
            tracker: Default::default(),
            gate: Default::default(),
            router: ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0)),
            game,
            config,
            track,
            catalog: catalog(vec![skill(200351, NAME)]),
        }
    }

    fn record(&mut self, source: AptitudeProvenance) {
        self.tracker.record_visual(&self.game.identity, self.game.turn, None, source, GRADES);
    }

    fn step(
        &mut self,
        frame: u64,
        scene: SceneId,
        controls: ObservedControls,
        status: Option<&TraineeStatus>,
    ) -> ActionIntent {
        let mut screen = crate::runtime_tests::screen(scene);
        screen.frame_id = frame;
        let (f, mapper) = blank_frame(frame, 5);
        let ctx = ScenarioContext::new(&self.game, &screen, &self.config, frame);
        let result = self
            .shop
            .drive_with_aptitudes(
                &f,
                &mapper,
                &self.game,
                &mut self.router,
                &ctx,
                &controls,
                Some(&self.catalog),
                self.track.clone(),
                frame,
                &mut self.tracker,
                &mut self.gate,
                status,
            )
            .unwrap()
            .0;
        self.shop.note_dispatched(frame, &self.game, &result);
        result
    }

    fn cold_attach(&mut self) {
        let validity = self.game.validity.as_mut().unwrap();
        validity.five_status[2] = false;
        validity.mood = false;
    }
}

#[test]
fn cold_attach_reads_once_across_overlays_and_reopens_after_inheritance() {
    let mut v = Visit::new();
    v.cold_attach();
    let open = tap_act((80, 15), "open trainee status for aptitudes");
    assert_eq!(v.step(1, SHOP, page(false), None), open);
    assert_eq!(v.shop.last_sent_frame, Some(1));
    let visit = v.shop.visit_seq;
    assert!(matches!(
        v.step(1, SceneId::Unknown, Default::default(), Some(&STATUS)),
        ActionIntent::Wait { .. }
    ));
    assert!(v.tracker.current().is_none());
    let early = TraineeStatus { close_button: None, ..STATUS };
    assert!(matches!(
        v.step(2, SceneId::SystemModal, Default::default(), Some(&early)),
        ActionIntent::Wait { .. }
    ));
    assert_eq!(v.tracker.current().unwrap().grades, GRADES);
    assert_eq!(
        v.step(3, SceneId::Unknown, Default::default(), Some(&STATUS)),
        tap_act((40, 130), "close trainee status modal")
    );
    assert_eq!(v.shop.last_sent_frame, Some(3));
    assert!(matches!(v.step(4, SHOP, page(false), Some(&STATUS)), ActionIntent::Wait { .. }));
    assert!(matches!(v.step(5, SHOP, Default::default(), None), ActionIntent::Wait { .. }));
    assert_eq!(v.step(6, SHOP, page(false), None), tap_act((80, 90), format!("stage skill: {NAME}")));
    assert_eq!(v.shop.visit_seq, visit);
    let summary = v.shop.take_latest_plan_summary().unwrap();
    assert_eq!(summary.purchase_order[0].skill_id, 200351);
    assert_eq!(v.tracker.current().unwrap().provenance, AptitudeProvenance::VisualStatusPanel);
    // No inheritance is due now, so a page that looks like one changes nothing.
    v.tracker.note_scene(SceneId::Inheritance, Some(45));
    assert!(!v.tracker.current().unwrap().stale);
    v.tracker.note_scene(SceneId::Inheritance, Some(30));
    v.shop.sync_scene(SceneId::Inheritance, &v.game.identity, v.game.turn);
    v.game.turn += 1;
    v.game.validity = Some(crate::VisionObservationValidity::ALL);
    assert_eq!(v.step(7, SHOP, page(false), None), open);
    assert_eq!(v.shop.visit_seq, visit + 1);
}


#[test]
fn failed_peek_is_spent_and_never_fills_invalid_values() {
    let mut v = Visit::new();
    v.cold_attach();
    let bad = TraineeStatus {
        grades: Default::default(),
        five_status: [Some(1), Some(2), Some(0), Some(4), Some(5)],
        mood: Some(6),
        ..STATUS
    };
    assert!(matches!(v.step(1, SHOP, page(false), None), ActionIntent::Tap { x: 80, y: 15, .. }));
    assert!(matches!(
        v.step(2, SHOP, Default::default(), Some(&bad)),
        ActionIntent::Tap { x: 40, y: 130, .. }
    ));
    assert!(matches!(v.step(3, SHOP, page(false), None), ActionIntent::Tap { y: 90, .. }));
    assert_eq!(v.shop.take_latest_plan_summary().unwrap().degradation_reason.as_deref(),
        Some("missing_visual_aptitude_factor_only"));
    assert!(v.tracker.current().is_none_or(|row| row.grades == Default::default()));

}


#[test]
fn modal_requires_unchanged_policy_visit_and_exact_aptitude_revision() {
    for change in ["none", "skills", "revision", "source", "post", "surface"] {
        let mut v = Visit::new();
        v.record(AptitudeProvenance::VisualPrepConfirm);
        assert!(matches!(v.step(1, SHOP, page(false), None), ActionIntent::Tap { y: 90, .. }));
        assert_eq!(v.step(2, SHOP, page(true), None), tap_act((40, 120), "confirm vision skill purchase"));
        match change {
            "skills" => {
                v.config.skill_prefs.must_buy_skill_ids.pop();
            }
            "revision" => v.record(AptitudeProvenance::VisualPrepConfirm),
            "source" => {
                v.tracker = Default::default();
                v.record(AptitudeProvenance::VisualStatusPanel);
            }
            "post" => v.track.visit_phase = SkillVisitPhase::MidCareer,
            "surface" => v.config.skill_prefs.surface = uma_core::RaceSurface::Dirt,
            _ => {}
        }
        let intent = v.step(3, SHOP, modal(), None);
        if change == "none" {
            assert!(matches!(intent, ActionIntent::ConsumableTap { .. }));
        } else {
            assert_eq!(intent, tap_act((20, 145), "cancel unowned skill confirm modal"), "{change}");
            assert!(v.shop.cached_vision_plan.is_none());
        }
    }
}



#[path = "visit_tests.rs"]
mod visit_tests;

#[test]
fn missing_breeding_priors_do_not_authorize_a_purchase() {
    let mut visit=Visit::new();
    visit.record(AptitudeProvenance::VisualPrepConfirm);
    visit.track.breeder_priors=None;
    let intent=visit.step(1, SHOP, page(false), None);
    assert!(matches!(intent,ActionIntent::Stop {..}),"{intent:?}");
    let summary=visit.shop.take_latest_plan_summary().unwrap();
    assert_eq!(summary.degradation_reason.as_deref(),Some("skill_data_missing"));
    assert!(summary.purchase_order.is_empty());
}

#[test]
fn a_lost_tap_on_the_trainee_status_is_repeated() {
    let mut v = Visit::new();
    v.cold_attach();
    let open = tap_act((80, 15), "open trainee status for aptitudes");
    // The driver's frame number is also its clock in ms.
    assert_eq!(v.step(1_000, SHOP, page(false), None), open);
    assert!(matches!(v.step(1_500, SHOP, page(false), None), ActionIntent::Wait { .. }));
    assert_eq!(v.step(3_100, SHOP, page(false), None), open);
    assert!(matches!(v.step(3_500, SHOP, page(false), None), ActionIntent::Wait { .. }));
}
