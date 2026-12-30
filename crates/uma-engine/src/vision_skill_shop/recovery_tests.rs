//! Lost touches, misread rows and unclear lists must not end a career.
use super::opt_tests::*;
use super::regressions::{moving_frame, page};
use super::*;
use uma_core::ActionIntent::{Swipe, Tap, Wait};
use uma_vision::ObservedScrollbar;

const TARGET: &str = "王牌较量";

struct Visit {
    ctrl: VisionSkillShopController,
    prefs: SkillPrefConfig,
    id: u64,
}

impl Visit {
    fn new(phase: SkillVisitPhase) -> Self {
        let mut ctrl = VisionSkillShopController::default();
        let g = vision_game(500);
        ctrl.sync_visit(SceneId::SkillPurchase, &g.identity, g.turn, phase);
        let prefs = SkillPrefConfig { skip_unknown_skills: true, ..opt_prefs() };
        Self { ctrl, prefs, id: 0 }
    }

    /// One picture, `ms` after the first one. `offset` moves the list.
    fn see(&mut self, ms: u64, offset: u64, shop: &ObservedSkillShop) -> ActionIntent {
        self.id += 1;
        let (mut f, m) = moving_frame(offset, 0);
        f.captured_at_ms = ms;
        let g = vision_game(500);
        let ctx = ShopContext { visit_phase: self.ctrl.visit_phase, ..ShopContext::breeding_fixture() };
        let (act, _) = self.ctrl.decide_with_track(
            &f, &m, &g, self.id, shop, Some(&opt_catalog()), &self.prefs, false, ctx,
        );
        self.ctrl.note_dispatched(self.id, &g, &act);
        act
    }
}

fn list(sp: u32, cards: Vec<uma_vision::SkillShopCard>) -> ObservedSkillShop {
    bar_shop(sp, cards, ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() }, None)
}

fn offer() -> ObservedSkillShop {
    list(500, vec![card(TARGET, Some(360), SkillPlusState::Available)])
}

fn staged(name: &str, sp: u32) -> ObservedSkillShop {
    let mut shop = list(sp, vec![card(name, Some(360), SkillPlusState::Disabled)]);
    shop.confirm_tap = Some((40, 120));
    shop.reset_tap = Some((70, 120));
    shop
}

fn is_tap(act: &ActionIntent, wanted: &str) -> bool {
    matches!(act, Tap { reason, .. } if reason == wanted)
}

#[test]
fn a_lost_plus_is_touched_again_only_while_the_points_are_unchanged() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    assert!(is_tap(&v.see(0, 1, &offer()), "stage skill: 王牌较量"));
    assert!(matches!(v.see(1_900, 1, &offer()), Wait { .. }), "the game may still answer");
    assert!(is_tap(&v.see(2_000, 1, &offer()), "stage skill: 王牌较量"));
    assert!(is_tap(&v.see(2_500, 1, &staged(TARGET, 140)), "confirm vision skill purchase"));
    // The confirmation page never came.
    assert!(matches!(v.see(4_000, 1, &staged(TARGET, 140)), Wait { .. }));
    assert!(matches!(v.see(4_500, 1, &staged(TARGET, 140)), Wait { .. }));
    assert!(is_tap(&v.see(4_600, 1, &staged(TARGET, 140)), "confirm vision skill purchase"));
}

#[test]
fn a_lost_plus_follows_only_the_same_quote_on_a_new_picture() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    v.prefs.staged_budgets[0].allow_fallback_skills = true;
    let row = |name, cost, y| {
        let mut c = card(name, Some(cost), SkillPlusState::Available);
        c.card_y_norm = f64::from(y) / 160.0;
        c.plus_tap = Some((80, y));
        c.minus_tap = None;
        c
    };
    let first = list(600, vec![row(TARGET, 360, 90), row("短途齿轮", 160, 110)]);
    assert!(matches!(v.see(0, 1, &first), Tap { x: 80, y: 90, .. }));
    assert_eq!(v.ctrl.target_quotes.len(), 2);

    // A different planned skill occupies the old position after a page change.
    let mut changed = page(list(600, vec![row("短途齿轮", 160, 90)]), false, true);
    assert!(matches!(v.see(2_000, 2, &changed), Wait { .. }));
    let mut target = row(TARGET, 360, 105);
    target.plus_tap = None;
    changed.cards.push(target);
    assert!(matches!(v.see(2_100, 2, &changed), Wait { .. }));
    changed.cards[1].plus_tap = Some((78, 105));
    changed.cards[1].cost = Some(180);
    assert!(matches!(v.see(2_200, 2, &changed), Wait { .. }));
    changed.cards[1].cost = Some(360);
    assert_eq!(v.see(2_300, 2, &changed), tap_act((78, 105), format!("stage skill: {TARGET}")));

    // Rolling back to the first page does not create another attempt.
    assert!(matches!(v.see(4_300, 1, &first), Wait { .. }));
    let mut answer = staged("", 240);
    answer.cards[0].card_y_norm = 105.0 / 160.0;
    answer.cards[0].minus_tap = Some((60, 105));
    answer.cards.insert(0, changed.cards[0].clone());
    assert!(is_tap(&v.see(4_500, 2, &answer), "stage skill: 短途齿轮"));
    assert!(is_tap(&v.see(6_500, 2, &answer), "stage skill: 短途齿轮"));
}

#[test]
fn a_late_selection_wins_over_stale_or_partial_shop_readings() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    assert!(is_tap(&v.see(0, 1, &offer()), "stage skill: 王牌较量"));
    let (mut old, mapper) = blank_frame(1, 10);
    old.captured_at_ms = 2_000;
    let (act, _) = v.ctrl.decide(&old, &mapper, &vision_game(500), 1, &offer(), Some(&opt_catalog()), &v.prefs, false);
    assert!(matches!(act, Wait { .. }));
    let mut partial = offer();
    partial.skill_pt = None;
    assert!(matches!(v.see(2_100, 1, &partial), Wait { .. }));
    partial.skill_pt = Some(500);
    partial.confirm_tap = Some((40, 120));
    assert!(matches!(v.see(2_200, 1, &partial), Wait { .. }));
    assert!(is_tap(&v.see(2_300, 1, &staged(TARGET, 140)), "confirm vision skill purchase"));
}

#[test]
fn a_misread_darkened_name_is_proven_by_its_place_and_the_exact_price() {
    for (name, y, sp, proven) in [
        ("牌较量", 0.5, 140, true),
        ("牌较量", 0.5, 150, false),
        ("牌较量", 0.8, 140, false),
        ("短途齿轮", 0.5, 140, false),
    ] {
        let mut v = Visit::new(SkillVisitPhase::PostCareer);
        let mut before = offer();
        before.cards[0].plus_tap = Some((80, 80));
        v.see(0, 1, &before);
        let mut after = staged(name, sp);
        after.cards[0].card_y_norm = y;
        let act = v.see(500, 1, &after);
        assert_eq!(is_tap(&act, "confirm vision skill purchase"), proven, "{name} {y} {sp}: {act:?}");
    }
}

/// 24 December, the end of a career: 束缚 read right at 0.87 to 0.88 once it was darkened.
#[test]
fn a_darkened_name_read_right_but_faintly_counts_at_its_place() {
    let step = PurchaseStep { skill_id: opt_catalog().find_skill_by_ocr(TARGET, true).unwrap().id, cost: 360 };
    let ctrl = VisionSkillShopController { batch_opening_sp: Some(500), stage_y: 80, ..Default::default() };
    let mut shop = staged(TARGET, 140);
    shop.cards[0].minus_tap = Some((60, 80));
    shop.cards[0].confidence = 0.70;
    assert!(ctrl.stage_observed(&step, &shop, Some(&opt_catalog()), 160));
    shop.cards[0].name_ocr = "短途齿轮".into();
    assert!(!ctrl.stage_observed(&step, &shop, Some(&opt_catalog()), 160));
}

#[test]
fn a_darkened_upgrade_after_scrolling_needs_the_neighbor_and_the_minus() {
    let cat = opt_catalog();
    let step = PurchaseStep { skill_id: 200012, cost: 90 };
    let mut ctrl = VisionSkillShopController {
        batch_opening_sp: Some(500),
        phase: ShopPhase::Locating { prior: None, retry: Some(step.clone()) },
        ..Default::default()
    };
    let mut neighbor = card("短途齿轮", Some(160), SkillPlusState::Available);
    neighbor.card_y_norm = 0.65;
    let before = list(500, vec![card("顺时针○", Some(90), SkillPlusState::Available), neighbor.clone()]);
    ctrl.upsert_visible(&before, 160, Some(&cat)).unwrap();
    ctrl.targets.insert(step.skill_id, state::Look { y: 80.0, tries: 0 });
    let mut after = list(410, vec![card("顺时针◎", Some(110), SkillPlusState::Available), neighbor]);
    after.confirm_tap = Some((40, 120));
    after.cards[0].confidence = 0.87;
    for row in &mut after.cards { row.card_y_norm -= 0.05; }
    let observed = |s: &ObservedSkillShop| ctrl.stage_observed(&step, s, Some(&cat), 160);
    assert!(observed(&after));
    after.cards[1].card_y_norm += 0.1;
    assert!(!observed(&after));
    after.cards[1].card_y_norm -= 0.1;
    after.cards[0].minus_tap = None;
    assert!(!observed(&after));
}

#[test]
fn a_skill_that_never_proves_itself_costs_only_that_skill() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    v.prefs.staged_budgets[0].allow_fallback_skills = true;
    let other = || card("短途齿轮", Some(160), SkillPlusState::Available);
    let both = || list(600, vec![card(TARGET, Some(360), SkillPlusState::Available), other()]);
    let mut wrong = staged(TARGET, 100);
    wrong.cards.push(other());
    let mut ms = 0;
    for _ in 0..2 {
        while !is_tap(&v.see(ms, 1, &both()), "stage skill: 王牌较量") {
            ms += 500;
            assert!(ms < 20_000);
        }
        assert!(matches!(v.see(ms + 2_000, 1, &wrong), Wait { reason, .. } if reason.contains("rescan")));
        ms += 2_500;
    }
    let act = (0..10).map(|i| v.see(ms + i * 500, 1, &both())).find(|a| matches!(a, Tap { reason, .. } if reason.starts_with("stage")));
    assert!(is_tap(act.as_ref().unwrap(), "stage skill: 短途齿轮"), "{act:?}");
}

#[test]
fn a_cart_with_an_unexpected_price_is_emptied_and_the_list_read_again() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    v.see(0, 1, &offer());
    assert!(matches!(v.see(500, 1, &staged(TARGET, 100)), Wait { .. }));
    assert!(matches!(v.see(2_000, 1, &staged(TARGET, 100)), Wait { reason, .. } if reason.contains("rescan")));
    assert!(is_tap(&v.see(2_500, 1, &staged(TARGET, 100)), "reset unowned skill cart"));
    assert!(is_tap(&v.see(3_000, 1, &offer()), "stage skill: 王牌较量"));
}

#[test]
fn a_lost_swipe_is_repeated() {
    let bar = |mut shop: ObservedSkillShop| {
        shop.scrollbar.thumb_y_norm = Some(0.2);
        shop
    };
    let top = bar(page(offer(), true, false));
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    assert!(matches!(v.see(0, 1, &top), Swipe { .. }));
    assert!(matches!(v.see(1_000, 1, &top), Wait { .. }));
    assert!(matches!(v.see(2_000, 1, &top), Swipe { .. }));
    assert_eq!(v.ctrl.scanned.len(), 1);
}

#[test]
fn an_unclear_list_is_read_three_times_then_left() {
    for (phase, unspent) in [(SkillVisitPhase::MidCareer, None), (SkillVisitPhase::PostCareer, Some("500"))] {
        let mut v = Visit::new(phase);
        v.prefs.skip_unknown_skills = false;
        let unread = list(500, vec![card("", Some(360), SkillPlusState::Available)]);
        for attempt in 0..2 {
            let act = v.see(attempt, 1, &unread);
            assert!(matches!(&act, Wait { reason, .. } if reason.contains("rescan")), "{act:?}");
        }
        let mut act = v.see(2, 1, &unread);
        if unspent.is_some() {
            assert!(matches!(&act, Wait { reason, .. } if reason.contains("one by one")), "{act:?}");
            act = v.see(3, 1, &unread);
        }
        assert!(is_tap(&act, "finish vision skill shop"), "{act:?}");
        let summary = v.ctrl.take_latest_plan_summary().and_then(|s| s.degradation_detail);
        assert_eq!(summary.as_deref(), unspent);
    }
}

#[test]
fn one_unreadable_price_costs_only_that_skill() {
    let mut v = Visit::new(SkillVisitPhase::PostCareer);
    v.prefs.staged_budgets[0].allow_fallback_skills = true;
    let shop = list(500, vec![
        card(TARGET, None, SkillPlusState::Available),
        card("短途齿轮", Some(160), SkillPlusState::Available),
    ]);
    assert!(matches!(v.see(0, 1, &shop), Wait { reason, .. } if reason.contains("rescan")));
    assert!(is_tap(&v.see(500, 1, &shop), "stage skill: 短途齿轮"));
}

#[test]
fn a_staged_ring_counts_when_the_next_ring_is_too_expensive() {
    let ctrl = VisionSkillShopController { batch_opening_sp: Some(152), ..Default::default() };
    let step = PurchaseStep { skill_id: 200012, cost: 81 };
    for state in [SkillPlusState::Disabled, SkillPlusState::Available] {
        let mut row = card("顺时针◎", Some(99), state);
        row.minus_tap = Some((10, 20));
        let mut shop = list(71, vec![row]);
        shop.confirm_tap = Some((40, 120));
        assert!(ctrl.stage_observed(&step, &shop, Some(&opt_catalog()), 160), "{state:?}");
        shop.skill_pt = Some(152);
        assert!(!ctrl.stage_observed(&step, &shop, Some(&opt_catalog()), 160));
        shop.skill_pt = Some(71);
        shop.cards[0].minus_tap = None;
        assert!(!ctrl.stage_observed(&step, &shop, Some(&opt_catalog()), 160));
    }
}
