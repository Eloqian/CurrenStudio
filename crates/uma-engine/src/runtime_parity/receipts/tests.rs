use super::*;
use crate::{ConsumableTx, ObservedControls, StateCommitter, StateProposal, TxState};
use uma_core::{ConsumableKind, ScenarioKind, StateSource};
use uma_vision::{ObservedFactorScreen, ScreenSnapshot};

fn matching_receipt(
    tx: &crate::ConsumableTx, d: Option<&crate::DailyObservation<'_>>, f: &crate::FlowInput<'_>,
    c: &crate::ObservedControls, g: &crate::CommittedSnapshot, s: &ScreenSnapshot,
) -> Option<String> { matching_receipt_with_uaf(tx, d, f, c, g, s, None).map(|(_, note)| note) }

pub(super) fn vision_game(scene: SceneId, turn: u16, skill_pt: u32) -> crate::CommittedSnapshot {
    let mut comm = StateCommitter::new("vm2", StateSource::Vision);
    comm.commit(StateProposal {
        run_id: "r-vision".into(),
        source: StateSource::Vision,
        source_epoch: comm.current_epoch(),
        scenario: ScenarioKind::Uaf,
        scene,
        turn,
        max_turn: 78,
        input_rev: 1,
        vital: 50,
        mood: 5,
        skill_pt,
        five_status: [1000; 5],
        has_illness: false,
        conversion_phase: format!("{scene:?}|obs=3ff"),
        conversion_ready: true,
        validity: Some(crate::VisionObservationValidity::ALL),
    })
    .unwrap()
}

pub(super) fn vis(scene: SceneId, conf: f32) -> ScreenSnapshot {
    ScreenSnapshot { frame_id: 1, scene, confidence: conf, stable: conf > 0.0 }
}

#[test]
fn any_card_of_the_choice_proves_an_evolution_once_the_page_waits() {
    let game = vision_game(SceneId::SkillEvolution, 67, 22);
    let tx = ConsumableTx {
        tx_id: 17, kind: ConsumableKind::PurchaseSkill, action_key: "evolve-11,21".into(),
        commit_seq: game.identity.commit_seq, state: TxState::Dispatched, receipt_note: None,
    };
    let matched = |ids: &[u32], prompt: bool, stable: bool| {
        let c = ObservedControls {
            skill_evolution: Some(uma_vision::ObservedSkillEvolution {
                is_complete_modal: true, is_reveal: true,
                confirm_tap: prompt.then_some((5, 7)), ..Default::default()
            }),
            evolved_skill_ids: ids.to_vec(), ..Default::default()
        };
        let screen = ScreenSnapshot { stable, ..vis(game.scene, 1.0) };
        matching_receipt_with_uaf(&tx, None, &c.as_flow_input(), &c, &game, &screen, None).is_some()
    };
    assert!(matched(&[11], true, true) && matched(&[21], true, true));
    assert!(!matched(&[2], true, true) && !matched(&[22], true, true) && !matched(&[], true, true));
    assert!(!matched(&[21], false, true) && !matched(&[21], true, false));
}

#[test]
fn named_shop_item_and_explicit_tp_amount_require_matching_evidence() {
    let scene = SceneId::SystemModal;
    let game = vision_game(scene, 12, 100);
    let c = ObservedControls {
        daily_choices: Some(vec![(crate::daily_flow::DailyChoice::Shop(crate::ShopEvidence::Page {
            sale: 42, page: 1, at_bottom: true, unreadable: false,
        }), (2,2))]), ..Default::default()
    };
    let matches = |kind, key: &str, token: &str, offers: &[crate::ShopOffer]| {
        let tx = ConsumableTx {
            tx_id: 1, kind, action_key: key.into(), commit_seq: game.identity.commit_seq,
            state: TxState::Dispatched, receipt_note: None,
        };
        let d = crate::DailyObservation {
            scene, stable: true, receipt: Some(token), shop_offers: offers, ..Default::default()
        };
        matching_receipt(&tx, Some(&d), &c.as_flow_input(), &c, &game, &vis(scene, 1.0)).is_some()
    };
    let shop = |offers: &[crate::ShopOffer]| matches(
        ConsumableKind::BuyShopItem, "daily-shop-1:42:10-Clock", "shop-SystemModal-10", offers,
    );
    assert!(!shop(&[]));
    let mut item = crate::ShopOffer {
        item_name: "Clock".into(), price: 10, purchased: false, target: (1, 1),
    };
    assert!(!shop(std::slice::from_ref(&item)));
    item.purchased = true;
    for (key,token) in [("daily-shop-1:43:10-Clock","shop-SystemModal-10"),("daily-shop-1:42:10-Clock","shop-SystemModal-9"),("daily-shop-1:42:10-Clock","shop-SystemModal-ok")] {
        assert!(!matches(ConsumableKind::BuyShopItem,key,token,std::slice::from_ref(&item)));
    }
    assert!(shop(&[item]));
    let tp = |token: &str| matches(
        ConsumableKind::UseStaminaItem, "prep-tp-drink-1-tp30-12", token, &[],
    );
    assert!(!tp("tp-SystemModal-ok"));
    assert!(!tp("tp-SystemModal-90"));
    assert!(tp("tp-SystemModal-30"));
}

#[test]
fn receipts_use_visual_scene_for_skill_buy_reroll_and_turn78_finish() {
    // 1. PurchaseSkill stays pending through both notices until the SP debit is visible.
    let g = vision_game(SceneId::CultivationLobby, 78, 500);
    let tx = ConsumableTx {
        tx_id: 1,
        kind: ConsumableKind::PurchaseSkill,
        action_key: "vision-skill-buy-r-vision-78-r0-batch201902:180-sp500".into(),
        commit_seq: g.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    let open_modal = ObservedControls { continue_button: Some((500, 900)), ..Default::default() };
    assert_eq!(matching_receipt(&tx, None, &open_modal.as_flow_input(), &open_modal, &g, &vis(SceneId::SkillPurchase, 1.0)), None);
    assert_eq!(matching_receipt(&tx, None, &open_modal.as_flow_input(), &open_modal, &g, &vis(SceneId::Unknown, 0.0)), None);

    let acquired_modal = ObservedControls { skill_acquired_close: Some((500, 900)), ..Default::default() };
    assert!(matching_receipt(&tx, None, &acquired_modal.as_flow_input(), &acquired_modal, &g, &vis(SceneId::SkillPurchase, 1.0)).is_none());

    // 2. RerollFactor resolves against visual FactorResult even when prior committed scene is Unknown.
    let g_end = vision_game(SceneId::Unknown, 78, 0);
    let tx_reroll = ConsumableTx {
        tx_id: 2,
        kind: ConsumableKind::RerollFactor,
        action_key: "tp-reroll-0-1-30".into(),
        commit_seq: g_end.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    let post_reroll = ObservedControls {
        factor_screen: Some(ObservedFactorScreen { reroll_remaining: Some(0), ..Default::default() }),
        ..Default::default()
    };
    assert!(matching_receipt(&tx_reroll, None, &post_reroll.as_flow_input(), &post_reroll, &g_end, &vis(SceneId::FactorResult, 1.0)).is_some());

    // 3. Turn 78 CommitTraining settles as soon as visual SkillPurchase/SkillEvolution appears.
    let tx_t78 = ConsumableTx {
        tx_id: 3,
        kind: ConsumableKind::CommitTraining,
        action_key: "turn-78-action-0".into(),
        commit_seq: g_end.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    assert!(matching_receipt(&tx_t78, None, &ObservedControls::default().as_flow_input(), &ObservedControls::default(), &g_end, &vis(SceneId::SkillPurchase, 1.0)).is_some());
}

#[test]
fn visual_reconcile_clears_post_career_reroll_on_newer_frame_only() {
    struct NoopDev;
    impl uma_core::DevicePort for NoopDev {
        fn tap_device_px(&self, _: i32, _: i32) -> Result<(), uma_core::DeviceError> { Ok(()) }
        fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), uma_core::DeviceError> { Ok(()) }
        fn long_press_device_px(&self, _: i32, _: i32, _: u32) -> Result<(), uma_core::DeviceError> { Ok(()) }
        fn press_key(&self, _: i32) -> Result<(), uma_core::DeviceError> { Ok(()) }
        fn capture_frame(&self) -> Result<uma_core::Frame, uma_core::DeviceError> { unreachable!() }
        fn device_info(&self) -> uma_core::DeviceInfo { unreachable!() }
    }

    let tmp = std::env::temp_dir().join(format!("uma_visual_rcpt_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let journal = tmp.join("journal.jsonl");
    let dev = std::sync::Arc::new(NoopDev);

    let mut comm = StateCommitter::new("vm2", StateSource::Vision);
    comm.switch_input_lease(uma_core::InputLease::Auto);
    let g = comm
        .commit(StateProposal {
            run_id: "r-vision".into(),
            source: StateSource::Vision,
            source_epoch: comm.current_epoch(),
            scenario: ScenarioKind::Uaf,
            scene: SceneId::Unknown,
            turn: 78,
            max_turn: 78,
            input_rev: 1,
            vital: 91,
            mood: 1,
            skill_pt: 22,
            five_status: [1192, 361, 974, 581, 669],
            has_illness: false,
            conversion_phase: "Unknown|obs=3ff".into(),
            conversion_ready: true,
            validity: Some(crate::VisionObservationValidity::ALL),
        })
        .unwrap();

    let mut ex = crate::ActionExecutor::open(dev.clone(), &journal, &comm).unwrap();
    let f10 = ScreenSnapshot { frame_id: 10, scene: SceneId::FactorResult, confidence: 1.0, stable: true };
    let intent3 = uma_core::ActionIntent::ConsumableTap {
        x: 621, y: 3490,
        consumable: uma_core::ConsumableKind::RerollFactor,
        action_key: "tp-reroll-0-3-30".into(),
        reason: "tp-reroll-0-3-30".into(),
    };
    ex.execute(&comm, &g.identity, &f10, &intent3).unwrap();
    let tx = ex.ledger().active().unwrap().clone();

    let after_controls = ObservedControls {
        factor_screen: Some(ObservedFactorScreen { reroll_remaining: Some(2), ..Default::default() }),
        ..Default::default()
    };
    let f11 = ScreenSnapshot { frame_id: 11, scene: SceneId::FactorResult, confidence: 1.0, stable: true };
    let rcpt = matching_receipt(&tx, None, &after_controls.as_flow_input(), &after_controls, &g, &f11)
        .expect("matching_receipt should fire for reroll 3 -> 2");
    assert_eq!(rcpt, "reroll-settled-3");

    assert!(matches!(ex.reconcile(&comm, &g.identity, tx.tx_id, &rcpt), Err(crate::ExecutionError::UnverifiedReceipt)));
    assert!(matches!(ex.reconcile_visual(&comm, &g.identity, &f10, tx.tx_id, &rcpt), Err(crate::ExecutionError::UnverifiedReceipt)));
    let f11_unstable = ScreenSnapshot { frame_id: 11, scene: SceneId::FactorResult, confidence: 0.0, stable: false };
    assert!(matches!(ex.reconcile_visual(&comm, &g.identity, &f11_unstable, tx.tx_id, &rcpt), Err(crate::ExecutionError::UnverifiedReceipt)));

    ex.reconcile_visual(&comm, &g.identity, &f11, tx.tx_id, &rcpt).unwrap();
    assert!(ex.ledger().active().is_none());

    let intent2 = uma_core::ActionIntent::ConsumableTap {
        x: 621, y: 3490,
        consumable: uma_core::ConsumableKind::RerollFactor,
        action_key: "tp-reroll-0-2-30".into(),
        reason: "tp-reroll-0-2-30".into(),
    };
    ex.execute(&comm, &g.identity, &f11, &intent2).unwrap();
    let tx2_id = ex.ledger().active().unwrap().tx_id;
    drop(ex);

    let mut reopened = crate::ActionExecutor::open(dev, &journal, &comm).unwrap();
    let f12 = ScreenSnapshot { frame_id: 12, scene: SceneId::FactorResult, confidence: 1.0, stable: true };
    assert!(matches!(
        reopened.reconcile_visual(&comm, &g.identity, &f12, tx2_id, "reroll-settled-2"),
        Err(crate::ExecutionError::UnverifiedReceipt)
    ));
    drop(reopened);
    let _ = std::fs::remove_dir_all(&tmp);
}



#[test]
fn unresolved_reroll_skill_buy_and_evolve_do_not_settle_on_missing_or_departure() {
    let g = vision_game(SceneId::FactorResult, 78, 500);
    let mk_tx = |kind, key: &str, seq| ConsumableTx {
        tx_id: 9, kind, action_key: key.into(), commit_seq: seq,
        state: TxState::Dispatched, receipt_note: None,
    };
    let two_left = mk_tx(ConsumableKind::RerollFactor, "tp-reroll-0-2-30", g.identity.commit_seq);
    let paid_tx = mk_tx(ConsumableKind::RerollFactor, "tp-reroll-0-1-30", g.identity.commit_seq);
    let missing_rem = ObservedControls {
        factor_screen: Some(ObservedFactorScreen { reroll_remaining: None, ..Default::default() }),
        ..Default::default()
    };
    let same_rem = ObservedControls {
        factor_screen: Some(ObservedFactorScreen { reroll_remaining: Some(2), ..Default::default() }),
        ..Default::default()
    };
    let empty = ObservedControls::default();
    assert_eq!(matching_receipt(&two_left, None, &missing_rem.as_flow_input(), &missing_rem, &g, &vis(SceneId::FactorResult, 1.0)), None);
    assert_eq!(matching_receipt(&two_left, None, &same_rem.as_flow_input(), &same_rem, &g, &vis(SceneId::FactorResult, 1.0)), None);
    assert_eq!(matching_receipt(&two_left, None, &empty.as_flow_input(), &empty, &g, &vis(SceneId::Home, 1.0)), None);
    assert_eq!(matching_receipt(&paid_tx, None, &missing_rem.as_flow_input(), &missing_rem, &g, &vis(SceneId::FactorResult, 1.0)), None);
    // Paid reroll settles once observed remaining drops below origin_rem.
    let paid_done = ObservedControls {
        factor_screen: Some(ObservedFactorScreen { reroll_remaining: Some(0), ..Default::default() }),
        ..Default::default()
    };
    assert!(matching_receipt(&paid_tx, None, &paid_done.as_flow_input(), &paid_done, &g, &vis(SceneId::FactorResult, 1.0)).is_some());

    // vision-skill-buy must not settle on mere page departure or unobserved vision skill_pt=0.
    let buy_tx = mk_tx(ConsumableKind::PurchaseSkill, "vision-skill-buy-r1-78-r0-batch201902:180-sp500", g.identity.commit_seq);
    let dismiss_elsewhere = ObservedControls { dismiss_notice: Some((10, 10)), ..Default::default() };
    assert_eq!(matching_receipt(&buy_tx, None, &empty.as_flow_input(), &empty, &g, &vis(SceneId::CultivationLobby, 1.0)), None);
    assert_eq!(matching_receipt(&buy_tx, None, &dismiss_elsewhere.as_flow_input(), &dismiss_elsewhere, &g, &vis(SceneId::SystemModal, 1.0)), None);
    let mut vcomm = StateCommitter::new("vm2", StateSource::Vision);
    let vp = super::super::state::vision_state_proposal(super::super::state::VisionProposalInput {
        prev_game: None, epoch: vcomm.current_epoch(), run_id: "r1", input_rev: 1, scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby, hud: None, locked_vital: None, observed_illness: None, conversion_ready: false,
    }).unwrap();
    let vg_unknown = vcomm.commit(vp).unwrap();
    assert_eq!(vg_unknown.skill_pt, 0);
    assert_eq!(matching_receipt(&buy_tx, None, &empty.as_flow_input(), &empty, &vg_unknown, &vis(SceneId::CultivationLobby, 1.0)), None);
    let hud_drop = ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { skill_pt: Some(320), ..Default::default() }),
        ..Default::default()
    };
    assert!(matching_receipt(&buy_tx, None, &hud_drop.as_flow_input(), &hud_drop, &vg_unknown, &vis(SceneId::CultivationLobby, 1.0)).is_some());

    // evolve- must not settle on modal dismissal or scene departure; requires confirmed purchase.
    let evo_tx = mk_tx(ConsumableKind::PurchaseSkill, "evolve-19", g.identity.commit_seq);
    let evo_list = ObservedControls {
        skill_evolution: Some(uma_vision::ObservedSkillEvolution { is_confirm_modal: false, ..Default::default() }),
        ..Default::default()
    };
    assert_eq!(matching_receipt(&evo_tx, None, &evo_list.as_flow_input(), &evo_list, &g, &vis(SceneId::SkillEvolution, 1.0)), None);
    assert_eq!(matching_receipt(&evo_tx, None, &empty.as_flow_input(), &empty, &g, &vis(SceneId::FactorResult, 1.0)), None);
    let mut evo_flow = empty.as_flow_input();
    evo_flow.skills = Some(crate::flow::SkillScreen { purchase_path: &[], purchased: &[(19, 0)], offers: &[], finish: (1, 1) });
    assert_eq!(matching_receipt(&evo_tx, None, &evo_flow, &empty, &g, &vis(SceneId::SkillEvolution, 1.0)).as_deref(), Some("evolve-settled-19"));
}
