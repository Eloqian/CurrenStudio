use crate::StateCommitter;
use uma_core::{SceneId, StateSource};

#[test]
fn alarm_receipts_reject_undated_and_different_turns_except_in_a_later_lobby() {
    use super::ReconciledTx;
    use crate::runtime_parity::receipts::AlarmUse;
    use crate::{ConsumableTx, TxState, runtime_tests::proposal};
    use uma_core::ConsumableKind::UseAlarmClock;

    let mut game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("run")).unwrap();
    let tx = |kind, key: &str| ConsumableTx {
        tx_id: 1,
        kind,
        action_key: key.into(),
        commit_seq: game.identity.commit_seq,
        state: TxState::Dispatched,
        receipt_note: None,
    };
    let read = |game: &crate::CommittedSnapshot, key: &str, scene| {
        ReconciledTx::for_receipt(&tx(UseAlarmClock, key), game, scene).and_then(|r| r.alarm)
    };
    for scene in [SceneId::RaceEntry, SceneId::CultivationLobby] {
        for turn in [37, 38, 39] {
            let settles = turn == 38 || turn == 37 && scene == SceneId::CultivationLobby;
            for (key, before) in [(format!("free-alarm-{turn}"), None), (format!("alarm-{turn}-2"), Some(2))] {
                assert_eq!(read(&game, &key, scene), settles.then_some(AlarmUse { turn, before }), "{key} {scene:?}");
            }
        }
        for undated in ["alarm-38", "free-alarm-", "alarm--2"] {
            assert_eq!(read(&game, undated, scene), None, "{undated}");
        }
    }
    game.validity = Some(Default::default());
    assert_eq!(read(&game, "alarm-38-0", SceneId::CultivationLobby), None);
}
