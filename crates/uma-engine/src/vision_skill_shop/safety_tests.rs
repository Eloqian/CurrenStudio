use super::*;
use uma_core::ConsumableKind;
use uma_vision::OcrTextBox;

fn ocr(text: &str) -> OcrTextBox {
    OcrTextBox {
        text: text.to_owned(),
        confidence: 0.99,
        rect_px: StageRect {
            x: 20,
            y: 65,
            width: 50,
            height: 10,
        },
    }
}

pub(super) fn modal(name: &str, cost: u32) -> ObservedControls {
    checkout_modal(name, 500, cost)
}

fn at(text: &str, y: u32) -> OcrTextBox {
    let mut b = ocr(text);
    b.rect_px.y = y;
    b
}

fn checkout_modal(name: &str, sp: u32, cost: u32) -> ObservedControls {
    ObservedControls {
        dismiss_notice: Some((20, 145)),
        continue_button: Some((70, 145)),
        skill_modal: observe_skill_modal(
            &ViewportMapper::from_size(90, 160).unwrap(),
            &[at("是否获得以下技能？", 40), ocr(name), at(&format!("技能点数 {sp}→{}", sp - cost), 96)],
            145,
        ),
        ..Default::default()
    }
}

pub(super) fn dispatch_modal(
    ctrl: &mut VisionSkillShopController,
    g: &CommittedSnapshot,
    catalog: &GameCatalog,
    frame_id: u64,
    name: &str,
    cost: u32,
) {
    assert!(matches!(ctrl.phase, ShopPhase::AwaitingModal));
    let approve = ctrl.confirm_batch(g, &checkout_modal(name, ctrl.batch_opening_sp.unwrap(), cost), Some(catalog), (70, 145));
    assert!(
        matches!(approve, ActionIntent::ConsumableTap { .. }),
        "{approve:?}"
    );
    ctrl.note_dispatched(frame_id, g, &approve);
}

fn one_skill() -> ObservedSkillShop {
    let mut shop = shop_obs(
        500,
        vec![card("阪神赛场○", Some(90), SkillPlusState::Available)],
        None,
    );
    shop.scrollbar.at_bottom = true;
    shop
}

#[test]
fn foreign_cart_blocks_scan_even_with_buyable_target() {
    let mut shop = one_skill();
    shop.confirm_tap = Some((45, 134));
    let (f, m) = dummy_frame(1, 10);
    let mut ctrl = VisionSkillShopController::default();
    let (a, _) = ctrl.decide(
        &f,
        &m,
        &game(78),
        1,
        &shop,
        Some(&test_catalog()),
        &breeder_prefs(),
        false,
    );
    assert!(
        matches!(a, ActionIntent::Stop { ref reason } if reason == "skill shop has unowned pre-staged cart")
    );
    assert!(ctrl.scanned.is_empty());
}

#[test]
fn staged_budget_waits_for_observed_turn_and_opening_sp() {
    let (f, m) = dummy_frame(1, 10);
    let mut ctrl = VisionSkillShopController::default();
    let mut shop = one_skill();
    let cat = test_catalog();
    let prefs = breeder_prefs();
    let mut invalid = game(78);
    invalid.validity.as_mut().unwrap().turn = false;
    for g in [game(0), invalid] {
        let (a, _) = ctrl.decide(&f, &m, &g, 1, &shop, Some(&cat), &prefs, false);
        assert!(matches!(a, ActionIntent::Wait { .. }));
    }
    shop.skill_pt = None;
    let (a, _) = ctrl.decide(&f, &m, &game(78), 1, &shop, Some(&cat), &prefs, false);
    assert!(matches!(a, ActionIntent::Wait { .. }));
    assert!(ctrl.batch_opening_sp.is_none());
}

#[test]
fn grey_or_missing_skill_and_unrelated_sp_drop_cannot_stage() {
    let (f, m) = dummy_frame(1, 10);
    let (g, cat, prefs) = (game(78), test_catalog(), breeder_prefs());
    let mut ctrl = VisionSkillShopController::default();
    ctrl.sync_scene(g.scene, &g.identity, g.turn);
    let (a, _) = ctrl.decide(&f, &m, &g, 1, &one_skill(), Some(&cat), &prefs, false);
    ctrl.note_dispatched(1, &g, &a);
    for cards in [
        vec![],
        vec![card("阪神赛场○", None, SkillPlusState::Disabled)],
    ] {
        let sh = shop_obs(410, cards, Some((45, 134)));
        let (act, _) = ctrl.decide(&f, &m, &g, 2, &sh, Some(&cat), &prefs, false);
        assert!(matches!(act, ActionIntent::Wait { .. }));
        assert!(ctrl.staged.is_empty());
    }
}

#[test]
fn skill_modal_requires_exact_ids_count_cost_and_opening_sp() {
    let (g, cat) = (game(78), test_catalog());
    let mut ctrl = VisionSkillShopController {
        phase: ShopPhase::AwaitingModal,
        staged: [(200052, 90)].into(),
        target_quotes: [(200052, 90)].into(),
        batch_opening_sp: Some(500),
        ..Default::default()
    };
    let mut wrong_count = modal("阪神赛场○", 90);
    if let Some(SkillModal::Checkout { labels, .. }) = &mut wrong_count.skill_modal {
        labels.push("阪神赛场○".into());
    }
    let mut unread = modal("阪神赛场○", 90);
    unread.skill_modal = observe_skill_modal(&ViewportMapper::from_size(90, 160).unwrap(), &[ocr("阪神赛场○"), at("是否获得以下技能？", 40)], 145);
    for c in [
        wrong_count,
        unread,
        modal("阪神赛场◎", 90),
        modal("阪神赛场○", 180),
    ] {
        let intent = ctrl.confirm_batch(&g, &c, Some(&cat), (70, 145));
        assert!(matches!(
            intent,
            ActionIntent::Stop { .. } | ActionIntent::Wait { .. }
        ));
    }
    ctrl.target_quotes.insert(200051, 110);
    let partial = ctrl.confirm_batch(&g, &modal("阪神赛场○", 90), Some(&cat), (70, 145));
    assert!(matches!(partial, ActionIntent::Stop { .. }));
    ctrl.target_quotes.remove(&200051);
    ctrl.batch_opening_sp = None;
    let act = ctrl.confirm_batch(&g, &modal("阪神赛场○", 90), Some(&cat), (70, 145));
    assert!(matches!(act, ActionIntent::Wait { .. }));
}

#[test]
fn unread_or_wrong_post_sp_keeps_ledger_and_visit_pending() {
    let (g, cat) = (game(78), test_catalog());
    let mut ctrl = VisionSkillShopController {
        phase: ShopPhase::AwaitingDebit,
        staged: [(200052, 90), (200101, 140)].into(),
        batch_opening_sp: Some(500),
        ..Default::default()
    };
    let tx = crate::ConsumableTx {
        tx_id: 1,
        kind: ConsumableKind::PurchaseSkill,
        action_key: "vision-skill-buy-run-78-r0-batch200052:90,200101:140-sp500".into(),
        commit_seq: g.identity.commit_seq,
        state: crate::TxState::Dispatched,
        receipt_note: None,
    };
    let (f, m) = dummy_frame(1, 10);
    for post in [None, Some(410), Some(269), Some(270)] {
        let mut shop = one_skill();
        shop.skill_pt = post;
        let mut c = ObservedControls {
            skill_shop: Some(shop.clone()),
            ..Default::default()
        };
        assert!(crate::runtime_parity::state::matching_receipt(
            &tx, None, &c.as_flow_input(), &c, &g, &screen(g.scene),
        ).is_none(), "a staged cart shows the same SP before payment");
        c.skill_cart_empty = true;
        let settled = crate::runtime_parity::state::matching_receipt(
            &tx,
            None,
            &c.as_flow_input(),
            &c,
            &g,
            &screen(g.scene),
        )
        .is_some();
        assert_eq!(settled, post == Some(270));
        let (act, _) = ctrl.decide(&f, &m, &g, 1, &shop, Some(&cat), &breeder_prefs(), !settled);
        if !settled {
            assert!(matches!(act, ActionIntent::Wait { .. }));
            assert_eq!(ctrl.spent_this_visit, 0);
            assert!(matches!(ctrl.phase, ShopPhase::AwaitingDebit));
        } else {
            assert_eq!(ctrl.spent_this_visit, 230);
        }
    }
}

#[test]
fn missing_cancel_button_on_owned_modal_cannot_fall_through_to_advance() {
    let g = game(78);
    let mut ctrl = VisionSkillShopController::default();
    ctrl.sync_scene(g.scene, &g.identity, g.turn);
    ctrl.phase = ShopPhase::AwaitingModal;
    let (f, m) = dummy_frame(1, 10);
    let cfg = AppConfig::default();
    let mut router = ScenarioRouter::new(
        BatchPolicy::default(),
        Watchdog::new(5_000, 20_000, 60_000, 0),
    );
    let scr = screen(SceneId::SkillPurchase);
    let ctx = ScenarioContext::new(&g, &scr, &cfg, 100);
    let partial = ObservedControls {
        continue_button: Some((70, 145)),
        ..Default::default()
    };
    let (act, _) = ctrl
        .drive(
            &f,
            &m,
            &g,
            &mut router,
            &ctx,
            &partial,
            Some(&test_catalog()),
            100,
        )
        .unwrap();
    assert!(matches!(act, ActionIntent::Wait { .. }));
}

#[test]
fn direct_lobby_receipt_leaves_no_unrecorded_debit() {
    let g = game(78);
    let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&Default::default());
    rt.catalog = Some(std::sync::Arc::new(test_catalog()));
    let shop = &mut rt.vision_skill_shop;
    shop.sync_scene(g.scene, &g.identity, g.turn);
    shop.learned = Some(vec![]);
    shop.staged.insert(200052, 90);
    shop.batch_opening_sp = Some(500);
    shop.phase = ShopPhase::AwaitingDebit;
    let tx = crate::ConsumableTx {
        tx_id: 1, kind: ConsumableKind::PurchaseSkill,
        action_key: shop.purchase_key(&g.identity.run_id, g.turn, 500),
        commit_seq: g.identity.commit_seq, state: crate::TxState::Dispatched, receipt_note: None,
    };
    let lobby = ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { skill_pt: Some(410), ..Default::default() }),
        ..Default::default()
    };
    let scene = SceneId::CultivationLobby;
    let (receipt, _) = crate::runtime_parity::receipts::matching_receipt_with_uaf(
        &tx, None, &lobby.as_flow_input(), &lobby, &g, &screen(scene), None,
    ).unwrap();
    rt.on_shop_receipt(&receipt, scene);
    rt.on_shop_receipt(&receipt, scene);
    let shop = &rt.vision_skill_shop;
    assert_eq!(shop.spent_this_visit, 90);
    assert_eq!(shop.completed_learned(&g.identity), Some(&[200052][..]));
    assert!(!matches!(shop.phase, ShopPhase::AwaitingDebit));
}

#[test]
fn reviewed_debit_resets_cart_and_only_charges_a_confirmed_purchase_once() {
    let g = game(78);
    for completed in [false, true] {
        let mut rt = crate::runtime_parity::state::RuntimeController::from_config(&Default::default());
        rt.catalog = Some(std::sync::Arc::new(test_catalog()));
        let shop = &mut rt.vision_skill_shop;
        shop.sync_scene(g.scene, &g.identity, g.turn);
        shop.learned = Some(vec![]);
        shop.staged.insert(200052, 90);
        shop.batch_opening_sp = Some(500);
        shop.phase = ShopPhase::AwaitingDebit;
        let tx = crate::ConsumableTx {
            tx_id: 1, kind: ConsumableKind::PurchaseSkill,
            action_key: shop.purchase_key(&g.identity.run_id, g.turn, 500),
            commit_seq: g.identity.commit_seq, state: crate::TxState::Dispatched, receipt_note: None,
        };
        shop.review_purchase("other", true, None);
        assert!(matches!(shop.phase, ShopPhase::AwaitingDebit));
        rt.on_transaction_reviewed(&tx, completed);
        rt.on_transaction_reviewed(&tx, true);
        let shop = &rt.vision_skill_shop;
        assert!(matches!(shop.phase, ShopPhase::RewindingToTop { swipes: 0 }));
        assert_eq!(shop.spent_this_visit, if completed { 90 } else { 0 });
        assert!(shop.staged.is_empty());
        assert_eq!(shop.learned.as_ref().unwrap().contains(&200052), completed);
    }
}

#[test]
fn checkout_rejects_unreadable_equal_cost_item_and_background_or_extra_labels() {
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let mut ctrl = VisionSkillShopController {
        staged: [(200052, 100)].into(),
        target_quotes: [(200052, 100)].into(),
        batch_opening_sp: Some(100),
        ..Default::default()
    };
    let g = game(78);
    let cat = test_catalog();
    let summary = at("技能点数 100→0", 93);
    let approved = ocr("阪神赛场○");
    let mut unknown = ocr("阪神赛场◎");
    unknown.confidence = 0.4;
    let mut verify = |items: &[OcrTextBox]| {
        let mut rows = items.to_vec();
        rows.push(at("是否获得以下技能？", 52));
        let controls = ObservedControls {
            skill_modal: observe_skill_modal(&mapper, &rows, 115), ..Default::default()
        };
        ctrl.confirm_batch(&g, &controls, Some(&cat), (65, 115))
    };
    for (x, y) in [(1, 65), (82, 65), (20, 35), (20, 110)] {
        let mut background = approved.clone();
        background.rect_px = StageRect { x, y, width: 7, height: 7 };
        let rows = [summary.clone(), unknown.clone(), background];
        assert!(!matches!(verify(&rows), ActionIntent::ConsumableTap { .. }));
    }
    for extra in [unknown, ocr("未识别"), approved.clone()] {
        assert!(!matches!(verify(&[summary.clone(), approved.clone(), extra]),
            ActionIntent::ConsumableTap { .. }));
    }
    assert!(matches!(verify(&[summary, approved]), ActionIntent::ConsumableTap { .. }));
}
