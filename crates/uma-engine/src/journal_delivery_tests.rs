use super::*;
use crate::TxState;
use crate::runtime_tests::{proposal, screen};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use uma_core::{DeviceInfo, Frame, StateSource};

struct OneTap(Mutex<Option<DeviceError>>);

impl DevicePort for OneTap {
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        Err(self.0.lock().unwrap().take().expect("duplicate tap"))
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
}

#[test]
fn only_proven_non_delivery_unblocks_spending_across_restarts() {
    let path =
        std::env::temp_dir().join(format!("delivery-{}.jsonl", crate::committer::boot_nonce()));
    let mut authority = StateCommitter::new("unit", StateSource::Vision);
    let id = authority.commit(proposal("run")).unwrap().identity;
    let known = screen(SceneId::Training);
    let intent = ActionIntent::ConsumableTap {
        x: 1,
        y: 2,
        consumable: ConsumableKind::CommitTraining,
        action_key: "train".into(),
        reason: "confirm".into(),
    };
    for ambiguous in [
        DeviceError::SdkError {
            op: "down",
            code: -1,
        },
        DeviceError::Io("lost reply".into()),
        DeviceError::InputCancelled,
    ] {
        let device = Arc::new(OneTap(Mutex::new(Some(ambiguous))));
        let open = || ActionExecutor::open(device.clone(), &path, &authority).unwrap();
        let mut exec = open();
        authority.cancel_input.store(true, Ordering::Release);
        let rejected = exec.execute(&authority, &id, &known, &intent).unwrap_err();
        assert!(matches!(
            rejected,
            ExecutionError::Device(DeviceError::PreContactRejected(_))
        ));
        assert!(exec.ledger().active().is_none());
        assert!(exec.journal.origin.is_none());
        drop(exec);

        authority.cancel_input.store(false, Ordering::Release);
        let mut exec = open();
        assert!(exec.ledger().active().is_none());
        assert!(exec.journal.origin.is_none());
        assert_eq!(
            exec.ledger().history()[0].receipt_note,
            Some(rejected.to_string())
        );
        assert!(matches!(
            exec.execute(&authority, &id, &known, &intent),
            Err(ExecutionError::Device(err)) if !err.is_definitive_pre_contact()
        ));
        let assert_blocked = |exec: &mut ActionExecutor<OneTap>| {
            let tx = exec.ledger().active().unwrap();
            assert_eq!((tx.tx_id, tx.state), (2, TxState::Dispatched));
            assert!(matches!(
                exec.execute(&authority, &id, &known, &intent),
                Err(ExecutionError::Ledger(LedgerError::PendingConflict { .. }))
            ));
        };
        assert_blocked(&mut exec);
        drop(exec);
        assert_blocked(&mut open());
        std::fs::remove_file(&path).unwrap();
    }
}
