use super::{
    tests::{vis, vision_game},
    *,
};
use crate::{ConsumableTx, DailyObservation, ObservedControls, TxState};
use uma_core::ConsumableKind::*;

fn matches(
    kind: uma_core::ConsumableKind,
    key: &str,
    scene: SceneId,
    receipt: Option<&str>,
    turn: u16,
) -> bool {
    let g = vision_game(scene, turn, 100);
    let tx = ConsumableTx {
        tx_id: 1,
        kind,
        action_key: key.into(),
        commit_seq: g.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    let d = DailyObservation {
        scene,
        stable: true,
        receipt,
        ..Default::default()
    };
    let c = ObservedControls::default();
    matching_receipt_with_uaf(
        &tx,
        Some(&d),
        &c.as_flow_input(),
        &c,
        &g,
        &vis(scene, 1.0),
        None,
    )
    .is_some()
}

#[test]
fn interruptions_and_navigation_never_settle_spends() {
    for scene in [
        SceneId::Home,
        SceneId::TitleStart,
        SceneId::ConnectionError,
        SceneId::PrepConfirm,
        SceneId::PrepScenario,
        SceneId::CultivationLobby,
        SceneId::EventChoice,
    ] {
        for (kind, key) in [
            (CommitTraining, "turn-2-action-1"),
            (UseStaminaItem, "prep-tp-drink-0"),
            (UseAlarmClock, "alarm-2-0"),
        ] {
            // A clock belongs to a race. The lobby means that race is no longer open.
            let over = kind == UseAlarmClock && scene == SceneId::CultivationLobby;
            assert_eq!(matches(kind, key, scene, None, 2), over, "{kind:?} on {scene:?}");
        }
    }
    assert!(matches(
        CommitTraining,
        "turn-2-action-1",
        SceneId::CultivationLobby,
        None,
        3
    ));
}

#[test]
fn daily_receipts_match_only_their_business_tag() {
    let cases = [
        (UseStaminaItem, "daily-recovery-1-drink-2-1-rp1", "recovery"),
        (UseScenarioItem, "daily-parfait-1-2", "parfait"),
        (UseGachaTicket, "ticket-1", "gacha"),
        (UseStaminaItem, "prep-tp-drink-0", "tp"),
    ];
    for (kind, key, tag) in cases {
        for (_, _, other) in cases {
            let token = format!("{other}-SystemModal-1");
            assert_eq!(
                matches(kind, key, SceneId::SystemModal, Some(&token), 2),
                tag == other
            );
        }
        assert!(!matches(
            kind,
            key,
            SceneId::SystemModal,
            Some("unknown"),
            2
        ));
    }
}

#[test]
fn alarm_use_requires_replay_or_an_increased_count_for_this_race() {
    let g = vision_game(SceneId::AlarmPrompt, 12, 100);
    let tx = ConsumableTx {
        tx_id: 1,
        kind: UseAlarmClock,
        action_key: "alarm-12-1".into(),
        commit_seq: g.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    for (count, scene, expected) in [
        (1, SceneId::AlarmPrompt, false),
        (2, SceneId::Home, false),
        (2, SceneId::AlarmPrompt, true),
        // The career was opened again. The clock counts as used.
        (1, SceneId::CultivationLobby, true),
    ] {
        let mut c = ObservedControls::default();
        c.alarm.used_in_run = Some(count);
        assert_eq!(
            matching_receipt_with_uaf(
                &tx,
                None,
                &c.as_flow_input(),
                &c,
                &g,
                &vis(scene, 1.0),
                None
            )
            .is_some(),
            expected
        );
    }
}

#[test]
fn evolution_receipt_requires_the_exact_portfolio_on_each_path() {
    let game = vision_game(SceneId::SkillEvolution, 12, 100);
    let mut tx = ConsumableTx {
        tx_id: 1, kind: PurchaseSkill, action_key: String::new(),
        commit_seq: game.identity.commit_seq, state: TxState::Dispatched, receipt_note: None,
    };
    for ids in [vec![], vec![41], vec![42, 41], vec![42, 42], vec![42], vec![41, 42, 42]] {
        let purchased: Vec<_> = ids.iter().map(|&id| (id, 1)).collect();
        for visual in [false, true] {
            let mut c = ObservedControls::default();
            if visual {
                c.skill_evolution = Some(uma_vision::ObservedSkillEvolution { is_complete_modal: true, ..Default::default() });
                c.evolved_skill_ids = ids.clone();
            }
            let mut flow = c.as_flow_input();
            if !visual {
                flow.skills = Some(crate::flow::SkillScreen {
                    purchased: &purchased, purchase_path: &[], offers: &[], finish: (1, 2),
                });
            }
            for (suffix, accepted) in [
                ("42", ids == [42]),
                ("41,42", ids == [42, 41]),
                ("42,42", false),
                ("41,42,", false),
                ("", false),
            ] {
                tx.action_key = format!("evolve-{suffix}");
                let result = matching_receipt_with_uaf(&tx, None, &flow, &c, &game, &vis(game.scene, 1.0), None);
                assert_eq!(result.is_some(), accepted, "{suffix} {ids:?} {visual}");
            }
        }
    }
}
