//! The visit after an inheritance across a restart on the same turn.
use super::resume::{Accepting, tap_at};
use super::*;
use crate::SessionRunStatus;
use crate::vision_skill_shop::{ShopContext, opt_tests::{bar_shop, card, opt_catalog}};
use uma_vision::{ObservedScrollbar, SkillPlusState};

const OPEN: (i32, i32) = (6, 7);
const BACK: (i32, i32) = (10, 145);

fn start(dir: &Temp) -> EngineService {
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.skill_priorities.insert(200012, 2);
    let e = EngineService::new(cfg);
    e.attach_device(Arc::new(Accepting), &dir.0.join("ledger.jsonl")).unwrap();
    e.set_vision_checkpoint_dir(&dir.0);
    {
        let mut rt = e.runtime.lock().unwrap();
        rt.catalog = Some(Arc::new(opt_catalog()));
        rt.skill_models = ShopContext::breeding_fixture().breeder_priors;
    }
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    e
}

fn lobby(e: &EngineService, turn: u16) -> Option<(i32, i32)> {
    feed(e, SceneId::CultivationLobby, None, ObservedControls { skill_open: Some(OPEN), ..hud(turn) });
    tap_at(e)
}

fn list() -> Option<uma_vision::ObservedSkillShop> {
    Some(bar_shop(150, vec![card("短途齿轮", Some(160), SkillPlusState::Disabled)],
        ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() }, None))
}

#[test]
fn a_restart_neither_loses_nor_repeats_the_visit_after_an_inheritance() {
    let dir = Temp::new();
    save(&dir, 31);
    let e = start(&dir);
    assert_eq!(lobby(&e, 31), Some(OPEN));
    drop(e);

    // The program ended before the visit did.
    let e = start(&dir);
    assert_eq!(lobby(&e, 31), Some(OPEN));
    feed(&e, SceneId::SkillPurchase, None, ObservedControls { skill_shop: list(), ..hud(31) });
    assert_eq!(tap_at(&e), Some(BACK), "{:?}", e.snapshot().latest_flow_intent);
    assert_ne!(lobby(&e, 31), Some(OPEN));
    drop(e);

    let e = start(&dir);
    assert_ne!(lobby(&e, 31), Some(OPEN));
    assert_eq!(e.runtime.lock().unwrap().vision_tracker.skill_visit_turn, Some(31));
    assert_ne!(lobby(&e, 32), Some(OPEN));
}

#[test]
fn a_visit_after_a_restart_on_the_list_happens_once() {
    let dir = Temp::new();
    save(&dir, 31);
    let e = start(&dir);
    let shop = || ObservedControls { skill_shop: list(), ..Default::default() };
    // The list shows neither the turn nor whether the career is over. The lobby does.
    feed(&e, SceneId::SkillPurchase, None, shop());
    assert_eq!(tap_at(&e), Some(BACK), "{:?}", e.snapshot().latest_flow_intent);
    assert_eq!(e.runtime.lock().unwrap().vision_tracker.skill_visit_turn, None);
    assert_eq!(lobby(&e, 31), Some(OPEN));
    feed(&e, SceneId::SkillPurchase, None, shop());
    assert_eq!(tap_at(&e), Some(BACK), "{:?}", e.snapshot().latest_flow_intent);
    assert_ne!(lobby(&e, 31), Some(OPEN));
    drop(e);
    let e = start(&dir);
    assert_ne!(lobby(&e, 31), Some(OPEN));
}

/// 24 December: the program was started inside the final shop and shopped as if during the career.
#[test]
fn a_start_inside_the_final_shop_buys_nothing_before_it_knows_the_phase() {
    use crate::vision_skill_shop::SkillVisitPhase;
    let dir = Temp::new();
    let e = start(&dir);
    let shop = |cart: bool| {
        let mut shop = list().unwrap();
        shop.cards[0] = card("顺时针○", Some(90), SkillPlusState::Available);
        if cart {
            (shop.confirm_tap, shop.reset_tap) = (Some((40, 120)), Some((70, 120)));
        }
        ObservedControls { skill_shop: Some(shop), ..Default::default() }
    };
    let phase = || e.runtime.lock().unwrap().vision_skill_shop.visit_phase();
    feed(&e, SceneId::SkillPurchase, None, shop(true));
    assert_eq!(tap_at(&e), Some((70, 120)), "what is in the cart is nobody's");
    feed(&e, SceneId::SkillPurchase, None, shop(false));
    assert_eq!((tap_at(&e), phase()), (Some(BACK), SkillVisitPhase::Unknown), "not even a wished skill");
    // The page after the last race offers the shop next to the way on.
    feed(&e, SceneId::SkillPurchase, None, ObservedControls {
        skill_open: Some(OPEN), continue_button: Some((8, 9)), ..Default::default()
    });
    assert_eq!((tap_at(&e), phase()), (Some(OPEN), SkillVisitPhase::PostCareer));
    feed(&e, SceneId::SkillPurchase, None, shop(false));
    assert_eq!(tap_at(&e), Some((80, 90)));
}

#[test]
fn a_skill_receipt_can_precede_or_follow_restoration_of_its_exact_order() {
    use uma_core::{ActionIntent, ConsumableKind::PurchaseSkill};
    use crate::executor::{PendingTxResolution as Review, PendingTxReview};
    for (early, same_order, same_career, paid) in [
        (true, true, true, true), (false, true, true, true), (true, false, true, true),
        (true, true, false, true), (true, true, true, false),
    ] {
        let dir = Temp::new();
        let e = dir.engine();
        feed(&e, SceneId::PrepConfirm, None, prep());
        feed(&e, SceneId::CultivationLobby, None, hud(31));
        let game = e.snapshot().game.unwrap();
        let order = format!("vision-skill-buy-{}-31-r0-batch200012:160-sp310", game.identity.run_id);
        let intent = ActionIntent::ConsumableTap {
            x: 1, y: 2, consumable: PurchaseSkill, action_key: order.clone(), reason: "pay".into(),
        };
        e.runtime.lock().unwrap().note_turn_action(&game, &intent, &[]);
        assert!(!fs::read_to_string(dir.file()).unwrap().contains(&game.identity.run_id));
        drop(e);
        let sent = if same_order { order } else { order.replace("200012", "200022") };
        resume::dispatch(&start(&dir), PurchaseSkill, &sent);
        let e = dir.engine();
        e.attach_device(Arc::new(Accepting), &dir.0.join("ledger.jsonl")).unwrap();
        if !early { feed(&e, SceneId::CultivationLobby, None, hud(31)); }
        let tx = e.snapshot().active_consumable.unwrap();
        e.resolve_pending_transaction(&PendingTxReview {
            tx_id: tx.tx_id, action_key: tx.action_key, account_id: None,
            instance_id: game.identity.instance_id.clone(), evidence: "checked balance".into(),
            outcome: if paid { Review::ConfirmedCompleted } else { Review::ConfirmedNotApplied },
        }).unwrap();
        assert!(!resume::pending(&e));
        assert!(e.snapshot().career.previous.is_none());
        drop(e);
        let e = dir.engine();
        if !same_career { feed(&e, SceneId::PrepConfirm, None, prep()); }
        feed(&e, SceneId::CultivationLobby, None, hud(if same_career { 31 } else { 1 }));
        let data: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
        let skills = data["log"]["skills"].as_array().unwrap();
        assert_eq!(skills.len(), usize::from(same_order && same_career && paid), "early={early} {sent}");
        if let Some(first) = skills.first() {
            assert_eq!(*first, serde_json::json!({"id":200012, "cost":160}));
        }
    }
}
