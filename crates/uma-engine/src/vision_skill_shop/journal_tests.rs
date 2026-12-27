use super::*;

#[test]
fn vision_mode_journals_owned_modal_survives_acquired_modal_rewinds_and_enforces_visit_cap() {
    let s = |id, name: &str, group_id, rarity, cost, grade| CatalogSkill {
        id,
        name: name.into(),
        group_id,
        rarity,
        rate: 1,
        grade,
        cost,
        display_order: id as i32,
        category: 0,
    };
    let cat = GameCatalog::from_parts(
        vec![],
        vec![
            s(201902, "正面较量", 20190, 1, 180, 217),
            s(201901, "王牌较量", 20190, 2, 400, 508),
            s(200101, "直线巧匠", 20010, 1, 150, 220),
        ]);
    let cfg = AppConfig {
        skill_prefs: SkillPrefConfig {
            buy_rule: SkillBuyRule::BestValue,
            avoid_double_circle: true,
            staged_budgets: vec![StagedSkillBudget {
                min_turn: 72,
                max_turn: 78,
                max_spend_pt: Some(330),
                reserve_pt: 0,
                allowed_skill_tiers: vec![vec![201902, 201901]],
                allow_fallback_skills: true,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let mut comm = StateCommitter::new("test", uma_core::StateSource::Vision);
    let mut prop = proposal("vision-run");
    prop.scenario = uma_core::ScenarioKind::Uaf;
    prop.turn = 78;
    prop.max_turn = 78;
    prop.scene = SceneId::SkillPurchase;
    prop.skill_pt = 500;
    let g1 = comm.commit(prop.clone()).unwrap();
    let mut router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    let mut ctrl = VisionSkillShopController::default();

    // Pass 1 picks 正面较量 (180 SP, defers 直线巧匠).
    let p_top = page(
        shop_obs(500, vec![card("正面较量", Some(180), SkillPlusState::Available)], None),
        true,
        false,
    );
    let p_bot = page(
        shop_obs(500, vec![card("直线巧匠", Some(150), SkillPlusState::Available)], None),
        false,
        false,
    );
    let mut step = |ctrl: &mut VisionSkillShopController,
                    frame: &Frame,
                    mapper: &ViewportMapper,
                    snap: &CommittedSnapshot,
                    fid: u64,
                    awaiting: bool,
                    c: &ObservedControls| {
        let mut scr = screen(SceneId::SkillPurchase);
        scr.frame_id = fid;
        let mut ctx = ScenarioContext::new(snap, &scr, &cfg, fid * 100);
        ctx.awaiting_receipt = awaiting;
        ctx.flow_input = c.as_flow_input();
        ctrl.drive(frame, mapper, snap, &mut router, &ctx, c, Some(&cat), fid * 100)
            .unwrap()
            .0
    };
    let (f1, m1) = dummy_frame(1, 10);
    let c1 = ObservedControls {
        skill_shop: Some(p_top.clone()),
        ..Default::default()
    };
    let a1 = step(&mut ctrl, &f1, &m1, &g1, 1, false, &c1);
    ctrl.note_dispatched(1, &g1, &a1);

    let (f2, m2) = dummy_frame(2, 70);
    let c2 = ObservedControls {
        skill_shop: Some(p_bot.clone()),
        ..Default::default()
    };
    let a2 = step(&mut ctrl, &f2, &m2, &g1, 2, false, &c2);
    ctrl.note_dispatched(2, &g1, &a2);

    let (f3, m3) = dummy_frame(3, 70);
    let c3 = ObservedControls {
        skill_shop: Some(page(p_bot, false, true)),
        ..Default::default()
    };
    let a3 = step(&mut ctrl, &f3, &m3, &g1, 3, false, &c3);
    assert!(matches!(a3, ActionIntent::Swipe { ref reason, .. } if reason == "scroll skill shop to target"), "{a3:?}");
    ctrl.note_dispatched(3, &g1, &a3);

    let (motion, mapper) = dummy_frame(4, 10);
    let mut moving = c1.clone();
    moving.skill_shop.as_mut().unwrap().cards[0].plus_tap = Some((80, 80));
    for (id, candidate) in [(4, &moving), (5, &c1), (5, &c1)] {
        let a = step(&mut ctrl, &motion, &mapper, &g1, id, false, candidate);
        assert!(matches!(a, ActionIntent::Wait { .. }));
    }
    let (f4, m4) = dummy_frame(6, 10);
    let a4 = step(&mut ctrl, &f4, &m4, &g1, 6, false, &c1);
    assert!(matches!(a4, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 正面较量"));
    ctrl.note_dispatched(6, &g1, &a4);

    let (f5, m5) = dummy_frame(7, 10);
    let c5 = ObservedControls {
        skill_shop: Some(staged_cart(500, "正面较量", 180)),
        ..Default::default()
    };
    let a5 = step(&mut ctrl, &f5, &m5, &g1, 7, false, &c5);
    assert!(matches!(a5, ActionIntent::Tap { ref reason, .. } if reason == "confirm vision skill purchase"));
    ctrl.note_dispatched(7, &g1, &a5);

    // Owned 2-button confirm modal emits ConsumableTap(PurchaseSkill).
    let (f6, m6) = dummy_frame(8, 15);
    let c6 = safety::modal("正面较量", 180);
    let a6 = step(&mut ctrl, &f6, &m6, &g1, 8, false, &c6);
    let tx_key = match &a6 {
        ActionIntent::ConsumableTap {
            consumable: uma_core::ConsumableKind::PurchaseSkill,
            action_key,
            reason,
            ..
        } => {
            assert_eq!(reason, "confirm vision skill modal");
            action_key.clone()
        }
        other => panic!("expected ConsumableTap(PurchaseSkill), got {other:?}"),
    };
    ctrl.note_dispatched(8, &g1, &a6);

    // While awaiting_receipt, acquired/confirm modal must wait rather than double-acting.
    let wait_a = step(&mut ctrl, &f6, &m6, &g1, 9, true, &c6);
    assert!(matches!(wait_a, ActionIntent::Wait { ref reason, .. } if reason == "await skill purchase receipt"));

    // The acquired notice can close while the ledger still awaits the exact debit.
    prop.skill_pt = 320;
    let g2 = comm.commit(prop).unwrap();
    let tx = crate::ConsumableTx {
        tx_id: 1,
        kind: uma_core::ConsumableKind::PurchaseSkill,
        action_key: tx_key,
        commit_seq: g1.identity.commit_seq,
        state: crate::TxState::Dispatched,
        receipt_note: None,
    };
    let c7 = ObservedControls {
        skill_acquired_close: Some((45, 104)),
        ..Default::default()
    };
    let s_shop = uma_vision::ScreenSnapshot {
        frame_id: 9,
        scene: SceneId::SkillPurchase,
        confidence: 1.0,
        stable: true,
    };
    assert!(
        crate::runtime_parity::state::matching_receipt(&tx, None, &c7.as_flow_input(), &c7, &g2, &s_shop)
            .is_none()
    );
    let a7 = step(&mut ctrl, &f6, &m6, &g2, 10, true, &c7);
    assert!(matches!(a7, ActionIntent::Tap { ref reason, .. } if reason == "close acquired skills modal"));
    ctrl.note_dispatched(10, &g2, &a7);

    // The list is known. The purchase that waited for this payment follows without another scan.
    let (f8, m8) = dummy_frame(11, 70);
    let c8 = ObservedControls {
        skill_shop: Some(page(
            shop_obs(320, vec![card("直线巧匠", Some(150), SkillPlusState::Available)], None),
            false,
            true,
        )),
        skill_cart_empty: true,
        ..Default::default()
    };
    assert!(
        crate::runtime_parity::state::matching_receipt(&tx, None, &c8.as_flow_input(), &c8, &g2, &s_shop)
            .is_some()
    );
    let a8 = step(&mut ctrl, &f8, &m8, &g2, 11, false, &c8);
    assert!(matches!(a8, ActionIntent::Wait { .. }), "{a8:?}");

    // Remaining visit cap = 330 - 180 = 150 -> 王牌较量 exceeds the remaining cap, so fallback picks 直线巧匠 (150)!
    let (f9, m9) = dummy_frame(12, 70);
    let a9 = step(&mut ctrl, &f9, &m9, &g2, 12, false, &c8);
    assert!(matches!(a9, ActionIntent::Tap { ref reason, .. } if reason == "stage skill: 直线巧匠"), "{a9:?}");
}
