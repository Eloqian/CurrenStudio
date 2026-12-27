use super::*;
use uma_core::{CommitSeq, InputLease, ScenarioKind, SceneId, SourceEpoch, StateSource};

fn sample_proposal(source: StateSource, epoch: u64, turn: u16) -> StateProposal {
    StateProposal {
        run_id: "run-001".into(),
        source,
        source_epoch: SourceEpoch(epoch),
        scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby,
        turn,
        max_turn: 67,
        input_rev: 0,
        vital: 85,
        mood: 5,
        skill_pt: 120,
        five_status: [400, 300, 350, 280, 320],
        has_illness: false,
        conversion_phase: "training".into(),
        conversion_ready: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

#[test]
fn hud_toggle_preserves_epoch_and_snapshot() {
    let mut c = StateCommitter::new("mumu-2", StateSource::Vision);
    let first = c.commit(sample_proposal(StateSource::Vision, 1, 12)).unwrap();
    assert_eq!(first.identity.commit_seq, CommitSeq(1));
    assert_eq!(first.identity.source_epoch, SourceEpoch(1));

    c.switch_input_lease(InputLease::HudReadOnly);
    assert_eq!(c.current_epoch(), SourceEpoch(1));
    let snap = c.latest().unwrap();
    assert!(snap.fresh);
    assert_eq!(snap.input_lease, InputLease::HudReadOnly);
    assert_eq!(snap.identity.commit_seq, CommitSeq(1));
}

#[test]
fn source_switch_bumps_epoch_and_rejects_stale_proposals() {
    let mut c = StateCommitter::new("mumu-2", StateSource::Vision);
    c.commit(sample_proposal(StateSource::Vision, 1, 12)).unwrap();

    let new_epoch = c.switch_source(StateSource::None);
    assert_eq!(new_epoch, SourceEpoch(2));
    assert!(!c.latest().unwrap().fresh);

    let stale = c.commit(sample_proposal(StateSource::Vision, 1, 13));
    assert!(matches!(
        stale,
        Err(CommitError::StaleEpoch {
            proposal: 1,
            active: 2
        })
    ));

    let back = c.switch_source(StateSource::Vision);
    assert_eq!(back, SourceEpoch(3));
    let second = c.commit(sample_proposal(StateSource::Vision, 3, 13)).unwrap();
    assert_eq!(second.identity.commit_seq, CommitSeq(2));
    assert!(second.fresh);
}

#[test]
fn same_turn_input_rev_commits_and_bumps_commit_seq() {
    let mut c = StateCommitter::new("mumu-2", StateSource::Vision);
    let mut p = sample_proposal(StateSource::Vision, 1, 12);
    p.scenario = ScenarioKind::Uaf;
    p.max_turn = 78;
    p.input_rev = 1;
    let first = c.commit(p.clone()).unwrap();
    assert_eq!(first.input_rev, 1);

    p.input_rev = 2;
    let second = c.commit(p).unwrap();
    assert_eq!(second.input_rev, 2);
    assert_eq!(second.identity.commit_seq, CommitSeq(2));
    assert!(c.current(&first.identity).is_err());
    assert!(c.current(&second.identity).is_ok());
}
