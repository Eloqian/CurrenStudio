//! The final shop through the real runtime, ledger and device port.
use super::recovery::RecoveryDevice;
use crate::vision_skill_shop::{ShopContext, SkillModal, opt_tests::*};
use crate::{EngineService, ObservedControls, SessionRunStatus};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use uma_core::{AppConfig, InputLease, SceneId};
use uma_vision::{ObservedScrollbar, SkillPlusState, SkillShopCard};

const TARGET: &str = "王牌较量";

struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Career {
    svc: EngineService,
    device: Arc<RecoveryDevice>,
    frame: u64,
    turn: u16,
    _dir: Scratch,
}

impl Career {
    fn new(name: &str) -> Self {
        let dir = Scratch(std::env::temp_dir().join(format!("uma-shop-{name}-{}", std::process::id())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let svc = EngineService::new(AppConfig { skill_prefs: opt_prefs(), ..Default::default() });
        let device = Arc::new(RecoveryDevice::default());
        svc.attach_device(device.clone(), &dir.0.join("ledger.jsonl")).unwrap();
        svc.attach_skill_models(ShopContext::breeding_fixture().breeder_priors);
        {
            let mut rt = svc.runtime.lock().unwrap();
            rt.catalog = Some(Arc::new(opt_catalog()));
            rt.recovery.bind_app("org.example.app", 0);
        }
        svc.set_input_lease(InputLease::Auto);
        svc.set_run_status(SessionRunStatus::Running);
        Self { svc, device, frame: 0, turn: 78, _dir: dir }
    }

    /// Shows one picture and returns how many touches the game has got so far.
    fn see(&mut self, ms: u64, page: &ObservedControls) -> usize {
        self.show(ms, page, true, SceneId::SkillPurchase)
    }

    fn show(&mut self, ms: u64, page: &ObservedControls, stable: bool, scene: SceneId) -> usize {
        self.frame += 1;
        let (mut page, turn) = (page.clone(), self.turn);
        page.hud_turn = Some(uma_vision::VisionTurnObservation {
            turn: Some(turn),
            skill_pt: page.skill_shop.as_ref().and_then(|s| s.skill_pt),
            ..Default::default()
        });
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| page.clone())));
        let (mut f, m) = blank_frame(self.frame, 10);
        f.captured_at_ms = ms;
        self.svc.runtime_bridge().step_observation_with_hint(&f, &m, stable, None, ms, Some((scene, None)));
        self.device.taps.load(Relaxed)
    }

    /// Everything up to the first payment touch.
    fn pay(&mut self) {
        assert_eq!(self.see(0, &list(500, vec![offer()])), 1, "{:?}", self.svc.snapshot().latest_flow_intent);
        assert_eq!(self.see(500, &cart()), 2);
        assert_eq!(self.see(1_000, &checkout(TARGET)), 3);
        assert_eq!(self.receipts(), [None]);
    }

    /// The page stands still, a picture a second, and gets no touch.
    fn still(&mut self, ms: std::ops::Range<u64>, page: &ObservedControls) {
        let (touches, receipts) = (self.device.taps.load(Relaxed), self.receipts());
        for ms in ms.step_by(1_000) {
            assert_eq!(self.see(ms, page), touches, "the server may still answer at {ms}");
            assert_eq!(self.receipts(), receipts, "{ms}");
        }
    }

    /// Receipt of every payment, the open one last.
    fn receipts(&self) -> Vec<Option<String>> {
        let exec = self.svc.executor.lock().unwrap();
        let ledger = exec.as_ref().unwrap().ledger();
        ledger.history().iter().chain(ledger.active()).map(|tx| tx.receipt_note.clone()).collect()
    }
}

fn offer() -> SkillShopCard {
    card(TARGET, Some(360), SkillPlusState::Available)
}

fn list(sp: u32, cards: Vec<SkillShopCard>) -> ObservedControls {
    let bar = ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() };
    ObservedControls { skill_shop: Some(bar_shop(sp, cards, bar, None)), skill_cart_empty: true, ..Default::default() }
}

fn cart() -> ObservedControls {
    let mut page = list(140, vec![card(TARGET, Some(360), SkillPlusState::Disabled)]);
    page.skill_shop.as_mut().unwrap().confirm_tap = Some((40, 120));
    page.skill_cart_empty = false;
    page
}

fn checkout(name: &str) -> ObservedControls {
    ObservedControls {
        dismiss_notice: Some((20, 145)),
        continue_button: Some((70, 145)),
        skill_modal: Some(SkillModal::Review(uma_vision::skill_scan::SkillReview {
            titles: vec![name.into()], gold: vec![None], top: true, bottom: true, thumb: None, balance: Some((500, 140)), swipe: (45, 100, 50),
        })),
        ..Default::default()
    }
}

fn paid() -> ObservedControls {
    list(140, vec![card(TARGET, None, SkillPlusState::Acquired)])
}

#[test]
fn an_unanswered_skill_button_cannot_keep_the_shop_alive() {
    let mut game = Career::new("silent-plus");
    let page = list(500, vec![offer()]);
    assert_eq!(game.see(0, &page), 1);
    assert_eq!(game.see(2_000, &page), 2);
    game.see(4_000, &page);
    game.see(6_000, &page);
    let taps = game.see(8_000, &page);
    let stall = game.svc.snapshot().watchdog_stall.unwrap();
    assert_eq!((taps, stall.level), (2, crate::StallLevel::Minor));
    assert!(game.receipts().is_empty());

    // A late answer or the player selecting this row still proves the original quote.
    assert_eq!(game.see(8_500, &cart()), 3);
    assert!(game.receipts().is_empty());
    assert_eq!(game.see(9_000, &checkout(TARGET)), 4);
    assert_eq!(game.receipts(), [None]);
}

#[test]
fn a_stuck_skill_button_reaches_normal_stall_recovery_without_a_payment() {
    let mut game = Career::new("stuck-plus");
    let page = list(500, vec![offer()]);
    assert_eq!(game.see(0, &page), 1);
    assert_eq!(game.see(2_000, &page), 2);
    game.still(3_000..60_000, &page);
    assert_eq!(game.device.launches.load(Relaxed), 0);
    assert_eq!(game.see(60_000, &page), 2);
    assert_eq!(game.device.launches.load(Relaxed), 1);
    assert!(game.receipts().is_empty());
}

#[test]
fn a_lost_payment_is_sent_once_more_under_a_new_transaction() {
    let mut game = Career::new("lost");
    game.pay();
    let page = checkout(TARGET);
    game.still(1_500..21_500, &page);
    assert_eq!(game.see(21_500, &page), 4);
    let lost = Some("vision-skill-buy-not-applied".to_owned());
    assert_eq!(game.receipts(), [lost.clone(), None]);
    // The repeat is lost as well: a person has to look, nothing is sent again.
    game.still(22_000..62_500, &page);
    assert_eq!(game.receipts(), [lost, None]);
}

#[test]
fn a_payment_is_not_called_lost_because_the_computer_slept() {
    let mut game = Career::new("slept");
    game.pay();
    let page = checkout(TARGET);
    // One picture before the sleep and the first ones after it. Then the clock is set back.
    game.see(1_500, &page);
    game.still(31_500..50_000, &page);
    game.still(20_000..40_000, &page);
    assert_eq!(game.see(40_000, &page), 4);
}

#[test]
fn a_repeated_payment_is_charged_once() {
    let mut game = Career::new("repeated");
    game.pay();
    game.still(1_500..21_500, &checkout(TARGET));
    assert_eq!(game.see(21_500, &checkout(TARGET)), 4);
    game.see(22_500, &paid());
    assert_eq!(game.receipts(), [
        Some("vision-skill-buy-not-applied".to_owned()), Some("vision-skill-buy-to-140-SkillPurchase".to_owned()),
    ]);
    assert_eq!(game.svc.snapshot().active_consumable, None);
}

#[test]
fn any_other_picture_after_a_payment_starts_the_wait_again() {
    let page = checkout(TARGET);
    let half = ObservedControls { dismiss_notice: None, ..page.clone() };
    let unread = ObservedControls { skill_modal: None, ..page.clone() };
    for (name, other, stable, scene) in [
        ("moving", page.clone(), false, SceneId::SkillPurchase),
        ("loading", page.clone(), true, SceneId::Unknown),
        ("button", half, true, SceneId::SkillPurchase),
        ("unread", unread, true, SceneId::SkillPurchase),
        ("cart", checkout("短途齿轮"), true, SceneId::SkillPurchase),
    ] {
        let mut game = Career::new(name);
        game.pay();
        game.still(1_500..15_000, &page);
        let touches = game.show(15_000, &other, stable, scene);
        game.still(16_000..36_000, &page);
        assert_eq!(game.receipts(), [None], "{name}");
        assert_eq!(game.see(36_000, &page), touches + 1, "{name}");
    }
}

#[test]
fn a_slow_payment_is_settled_by_its_points() {
    let mut game = Career::new("slow");
    game.pay();
    game.still(1_500..21_500, &checkout(TARGET));
    game.see(21_500, &paid());
    assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
}

#[test]
fn a_payment_that_loses_the_line_is_retried_by_the_game_and_charged_once() {
    let mut game = Career::new("offline");
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
    }
    game.pay();
    let page = checkout(TARGET);
    let dialog = ObservedControls { continue_button: Some((70, 100)), ..Default::default() };
    let mut touches = 3;
    // Every attempt shows the old page again, then an unread one, then the dialog.
    for ms in (2_000..112_000).step_by(22_000) {
        touches += 1;
        assert_eq!(game.show(ms, &dialog, true, SceneId::ConnectionError), touches, "{ms}");
        assert_eq!(game.see(ms + 300, &page), touches, "{ms}");
        assert_eq!(game.show(ms + 2_000, &page, true, SceneId::Unknown), touches, "{ms}");
        assert_eq!(game.receipts(), [None]);
    }
    assert_eq!((touches, game.svc.snapshot().run_status), (8, SessionRunStatus::Running));
    game.see(93_000, &paid());
    assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
    assert_eq!(game.device.launches.load(Relaxed), 0);
}

/// The pages behind the shop name the phase. A payment is settled before one is asked for.
#[test]
fn a_handoff_during_a_payment_settles_it_before_the_phase_is_asked() {
    let mut game = Career::new("handoff");
    game.turn = 72;
    let hub = ObservedControls { skill_open: Some((6, 7)), continue_button: Some((8, 9)), ..Default::default() };
    assert_eq!(game.see(0, &hub), 1);
    assert_eq!(game.see(1_000, &list(500, vec![offer()])), 2, "{:?}", game.svc.snapshot().latest_flow_intent);
    assert_eq!(game.see(1_500, &cart()), 3);
    assert_eq!(game.see(2_000, &checkout(TARGET)), 4);
    game.svc.set_input_lease(InputLease::HudReadOnly);
    game.svc.set_input_lease(InputLease::Auto);
    // The points went down by the price, so the payment is done. Then the phase is asked for.
    assert_eq!(game.see(3_000, &paid()), 5, "{:?}", game.svc.snapshot().latest_flow_intent);
    assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
    assert_eq!(game.see(5_000, &hub), 6, "{:?}", game.svc.snapshot().latest_flow_intent);
    assert_eq!(game.svc.runtime.lock().unwrap().vision_skill_shop.visit_phase(), crate::vision_skill_shop::SkillVisitPhase::PostCareer);
    assert_eq!(game.see(7_000, &paid()), 7);
    assert_eq!(game.see(9_000, &hub), 8, "{:?}", game.svc.snapshot().latest_flow_intent);
    assert!(matches!(game.svc.snapshot().latest_flow_intent, Some(uma_core::ActionIntent::Tap { reason, .. }) if reason == "finish post-run skill hub"));
}

#[test]
fn an_unread_learned_row_does_not_block_the_purchase() {
    let mut game = Career::new("learned");
    let learned = card("", None, SkillPlusState::Acquired);
    assert_eq!(game.see(0, &list(500, vec![offer(), learned])), 1);
    let id = game.svc.snapshot().game.unwrap().identity;
    let rt = game.svc.runtime.lock().unwrap();
    assert_eq!(rt.vision_skill_shop.completed_learned(&id), None, "the inventory stays incomplete");
}

#[test]
fn an_unread_offer_after_the_career_costs_only_itself() {
    let mut game = Career::new("unread");
    let unread = || card("", Some(100), SkillPlusState::Available);
    let page = list(500, vec![offer(), unread()]);
    // Three looks at the whole list, then what is readable is bought on its own.
    let ms = (0..6).map(|n| n * 1_000).find(|&ms| game.see(ms, &page) == 1).expect("the readable skill is bought");
    assert!(ms >= 3_000, "{ms}");
    assert_eq!(game.see(ms + 500, &cart()), 2);
    assert_eq!(game.see(ms + 1_000, &checkout(TARGET)), 3);
    let after = list(140, vec![card(TARGET, None, SkillPlusState::Acquired), unread()]);
    assert_eq!(game.see(ms + 2_000, &after), 4);
    assert!(matches!(game.svc.snapshot().latest_flow_intent, Some(uma_core::ActionIntent::Tap { reason, .. }) if reason == "finish vision skill shop"));
    let plan = game.svc.snapshot().latest_skill_plan.unwrap();
    assert_eq!((plan.degradation_reason.as_deref(), plan.degradation_detail.as_deref()), (Some("skill_points_unspent"), Some("140")));
    assert_eq!(game.svc.snapshot().run_status, SessionRunStatus::Running);
    assert_eq!(game.receipts().len(), 1);
    assert_eq!(game.device.launches.load(Relaxed), 0);
}

/// A player's report of 28 December: the shop stood still on every visit, for turns on end.
#[test]
fn a_payment_settled_while_paused_does_not_hold_up_the_next_visit() {
    for (name, later) in [("paused-turn", 34), ("paused-career", 2)] {
        let mut game = Career::new(name);
        game.turn = 31;
        let lobby = ObservedControls::default();
        game.show(0, &lobby, true, SceneId::CultivationLobby);
        assert_eq!(game.see(1_000, &list(500, vec![offer()])), 1, "{:?}", game.svc.snapshot().latest_flow_intent);
        assert_eq!(game.see(1_500, &cart()), 2);
        assert_eq!(game.see(2_000, &checkout(TARGET)), 3);
        game.svc.set_run_status(SessionRunStatus::paused("manual"));
        game.see(3_000, &paid());
        assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
        // The player leaves the shop by hand and goes on.
        game.turn = later;
        for ms in [5_000, 6_000, 7_000] {
            game.show(ms, &lobby, true, SceneId::CultivationLobby);
        }
        game.svc.set_run_status(SessionRunStatus::Running);
        game.show(8_000, &lobby, true, SceneId::CultivationLobby);
        let before = game.device.taps.load(Relaxed);
        let touches = (9_000..13_000).step_by(1_000).map(|ms| game.see(ms, &list(500, vec![offer()]))).max();
        assert!(touches > Some(before), "{name}: {:?}", game.svc.snapshot().latest_flow_intent);
    }
}

#[test]
fn skills_bought_by_hand_after_a_payment_lead_to_another_look() {
    let mut game = Career::new("by-hand");
    game.pay();
    game.svc.set_run_status(SessionRunStatus::paused("manual"));
    game.see(3_000, &paid());
    assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
    let bought = list(12, vec![card(TARGET, None, SkillPlusState::Acquired)]);
    game.see(5_000, &bought);
    game.svc.set_run_status(SessionRunStatus::Running);
    let touches = (6_000..12_000).step_by(1_000).map(|ms| game.see(ms, &bought)).max();
    assert!(touches > Some(3), "{:?}", game.svc.snapshot().latest_flow_intent);
    assert_eq!(game.receipts().len(), 1);
}

/// The same after the career: the page behind the shop is the last one before the factors.
#[test]
fn a_payment_settled_while_paused_does_not_hold_up_the_end_of_the_career() {
    // The page behind the shop, and its question whether the career may end.
    let question = ObservedControls { career_completion: Some((8, 9)), continue_button: Some((8, 9)), dismiss_notice: Some((3, 9)), ..Default::default() };
    for (name, behind) in [("paused-end", None), ("paused-question", Some(question))] {
        let mut game = Career::new(name);
        let hub = ObservedControls { skill_open: Some((6, 7)), continue_button: Some((8, 9)), ..Default::default() };
        game.see(0, &hub);
        let before = game.see(1_000, &list(500, vec![offer()]));
        assert_eq!(game.see(1_500, &cart()), before + 1);
        assert_eq!(game.see(2_000, &checkout(TARGET)), before + 2);
        game.svc.set_run_status(SessionRunStatus::paused("manual"));
        game.see(3_000, &paid());
        assert_eq!(game.receipts(), [Some("vision-skill-buy-to-140-SkillPurchase".to_owned())]);
        let behind = behind.unwrap_or(hub);
        game.see(5_000, &behind);
        game.svc.set_run_status(SessionRunStatus::Running);
        let touches = (6_000..10_000).step_by(1_000).map(|ms| game.see(ms, &behind)).max();
        assert!(touches > Some(before + 2), "{name}: {:?}", game.svc.snapshot().latest_flow_intent);
    }
}
