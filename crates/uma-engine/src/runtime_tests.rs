//! Tests shared by the disk-backed adapter and device boundary.
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use uma_core::{
    ActionIntent, ConsumableKind, DeviceError, DeviceInfo, DevicePort, Frame, InputLease,
    ScenarioKind, SceneId, SourceEpoch, StateSource,
};
use uma_vision::ScreenSnapshot;

use crate::*;

pub(super) fn proposal(run: &str) -> StateProposal {
    StateProposal {
        run_id: run.into(),
        source: StateSource::Vision,
        source_epoch: SourceEpoch(1),
        scenario: ScenarioKind::Uaf,
        scene: SceneId::Training,
        turn: 38,
        max_turn: 67,
        input_rev: 0,
        vital: 67,
        mood: 4,
        skill_pt: 125,
        five_status: [300; 5],
        has_illness: false,
        conversion_phase: "training".into(),
        conversion_ready: true,
        validity: Some(VisionObservationValidity::ALL),
    }
}

pub(super) fn screen(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 77,
        scene,
        confidence: 1.0,
        stable: true,
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("uma-runtime-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for entry in fs::read_dir(&self.0).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        fs::remove_dir(&self.0).unwrap();
    }
}

#[derive(Default)]
struct Device {
    taps: AtomicUsize,
    fail: bool,
}
impl DevicePort for Device {
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        if self.fail {
            Err(DeviceError::NotConnected)
        } else {
            Ok(())
        }
    }
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
}

fn purchase() -> ActionIntent {
    ActionIntent::ConsumableTap {
        x: 1,
        y: 2,
        consumable: ConsumableKind::PurchaseSkill,
        action_key: "skill-14".into(),
        reason: "purchase".into(),
    }
}

#[test]
fn lease_unknown_and_stale_identity_refuse_touch_and_navigation_skips_journal() {
    let tmp = Scratch::new();
    let path = tmp.0.join("ledger.jsonl");
    let mut authority = StateCommitter::new("unit", StateSource::Vision);
    let id = authority.commit(proposal("run")).unwrap().identity;
    let device = Arc::new(Device::default());
    let mut exec = ActionExecutor::open(device.clone(), &path, &authority).unwrap();
    assert!(ActionExecutor::open(device.clone(), &path, &authority).is_err());
    let known = screen(SceneId::SkillPurchase);
    let tap = ActionIntent::Tap {
        x: 2,
        y: 3,
        reason: "open".into(),
    };
    authority.switch_input_lease(InputLease::HudReadOnly);
    for action in [
        tap.clone(),
        purchase(),
        ActionIntent::Stop {
            reason: "done".into(),
        },
    ] {
        assert!(matches!(
            exec.execute(&authority, &id, &known, &action),
            Err(ExecutionError::HudReadOnly)
        ));
    }
    authority.switch_input_lease(InputLease::Auto);
    for action in [
        ActionIntent::Wait {
            ms: 1,
            reason: "observe".into(),
        },
        ActionIntent::Stop {
            reason: "done".into(),
        },
    ] {
        exec.execute(&authority, &id, &known, &action).unwrap();
    }
    assert!(matches!(
        exec.execute(&authority, &id, &screen(SceneId::Unknown), &tap),
        Err(ExecutionError::Unobserved)
    ));
    assert_eq!(device.taps.load(Ordering::Relaxed), 0);
    exec.execute(&authority, &id, &known, &tap).unwrap();
    authority.switch_source(StateSource::None);
    assert!(matches!(
        exec.execute(&authority, &id, &known, &purchase()),
        Err(ExecutionError::Commit(CommitError::StaleSnapshot))
    ));
    assert_eq!(device.taps.load(Ordering::Relaxed), 1);
    drop(exec);
    assert_eq!(fs::metadata(path).unwrap().len(), 0);
}

#[test]
fn service_dispatch_and_hud_snapshot_share_one_journal_and_authority() {
    let tmp = Scratch::new();
    let engine = EngineService::new(uma_core::AppConfig {
        ..Default::default()
    });
    let device = Arc::new(Device::default());
    engine
        .attach_device(device.clone(), &tmp.0.join("actions.jsonl"))
        .unwrap();
    let game = engine.commit_vision(proposal("run")).unwrap();
    let known = screen(SceneId::Training);
    let cfg = engine.config_snapshot();
    let mut ctx = ScenarioContext::new(&game, &known, &cfg, 1);
    let selected = flow::TurnOption { train: 3, target: (51, 62), visual_score: Some(90), consumes: None };
    ctx.flow_input.selected_training = Some(3);
    let decision = FlowDecision { identity: game.identity.clone(), frame_id: known.frame_id,
        intent: crate::scenarios::career_actions::turn_action(&ctx, Some(&selected)),
        stall: Watchdog::new(10,20,30,0).evaluate(1, known.scene, false),
    };
    let later_frame = ScreenSnapshot {
        frame_id: known.frame_id + 1,
        ..known.clone()
    };
    assert!(engine.execute_decision(&decision, &later_frame).is_err());
    engine.set_input_lease(InputLease::HudReadOnly);
    assert!(matches!(
        engine.execute_decision(&decision, &known),
        Err(ExecutionError::HudReadOnly)
    ));
    engine.set_input_lease(InputLease::Auto);
    engine.execute_decision(&decision, &known).unwrap();
    assert!(matches!(
        engine.execute_decision(&decision, &known),
        Err(ExecutionError::Ledger(LedgerError::PendingConflict { .. }))
    ));
    assert_eq!(device.taps.load(Ordering::Relaxed), 1);
    let pending = engine.snapshot().active_consumable.unwrap();
    assert_eq!(pending.kind, ConsumableKind::CommitTraining);
    let next = engine
        .commit_vision(StateProposal {
            turn: game.turn + 1,
            ..proposal("run")
        })
        .unwrap();
    engine
        .reconcile_action(&next.identity, pending.tx_id, "turn advanced")
        .unwrap();
    assert!(engine.snapshot().active_consumable.is_none());
}

#[test]
fn crash_at_either_side_of_device_call_requires_new_same_run_receipt() {
    for recovered_state in [TxState::Intended, TxState::Dispatched] {
        let tmp = Scratch::new();
        let path = tmp.0.join("journal");
        let mut authority = StateCommitter::new("unit", StateSource::Vision);
        let id = authority.commit(proposal("first")).unwrap().identity;
        let device = Arc::new(Device {
            fail: true,
            ..Default::default()
        });
        let known = screen(SceneId::SkillPurchase);
        let mut exec = ActionExecutor::open(device.clone(), &path, &authority).unwrap();
        assert!(matches!(
            exec.execute(&authority, &id, &known, &purchase()),
            Err(ExecutionError::Device(_))
        ));
        drop(exec);
        let original = fs::read_to_string(&path).unwrap();
        let (intent, dispatched) = original.split_once('\n').unwrap();
        assert!(dispatched.contains("device not connected"));
        if recovered_state == TxState::Intended {
            // Crash after reaching the device but before the dispatch record's newline.
            fs::write(&path, format!("{intent}\n{{\"state\":\"disp")).unwrap();
        }
        let mut resumed = StateCommitter::new("unit", StateSource::Vision);
        let cached = resumed.commit(proposal("first")).unwrap().identity;
        let mut exec = ActionExecutor::open(device.clone(), &path, &resumed).unwrap();
        assert_eq!(exec.ledger().active().unwrap().state, recovered_state);
        assert!(matches!(
            exec.execute(&resumed, &cached, &known, &purchase()),
            Err(ExecutionError::Ledger(LedgerError::PendingConflict { .. }))
        ));
        assert!(matches!(
            exec.reconcile(&resumed, &cached, 1, "receipt"),
            Err(ExecutionError::UnverifiedReceipt)
        ));
        let other = resumed.commit(proposal("second")).unwrap().identity;
        assert!(matches!(
            exec.reconcile(&resumed, &other, 1, "receipt"),
            Err(ExecutionError::UnverifiedReceipt)
        ));
        let fresh = resumed.commit(proposal("first")).unwrap().identity;
        exec.reconcile(&resumed, &fresh, 1, "learned skill 14")
            .unwrap();
        assert_eq!(device.taps.load(Ordering::Relaxed), 1);
        drop(exec);
        let exec = ActionExecutor::open(device.clone(), &path, &resumed).unwrap();
        assert!(exec.ledger().active().is_none());
        assert_eq!(
            exec.ledger().history()[0].receipt_note.as_deref(),
            Some("learned skill 14")
        );
    }
}

pub(crate) fn game_data_files() -> std::collections::BTreeMap<String, Vec<u8>> {
    let dir=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data");
    uma_vision::read_catalog_members(&dir, &uma_brain::game_data::TABLES).unwrap()
}

pub(crate) fn packaged_cards() -> &'static uma_brain::CardDatabase {
    static DB: std::sync::OnceLock<uma_brain::CardDatabase> = std::sync::OnceLock::new();
    DB.get_or_init(|| uma_brain::game_data::GameData::decode(&game_data_files()).unwrap().cards)
}

pub(crate) const EFFECTLESS_CARD: u32 = 999999;

pub(crate) fn data_with_effectless_card() -> uma_brain::game_data::GameData {
    let mut files = game_data_files();
    let mut cards: serde_json::Value = serde_json::from_slice(&files["cards.json"]).unwrap();
    cards["entries"].as_array_mut().unwrap().push(serde_json::json!({
        "id": EFFECTLESS_CARD, "name": "Fixture", "rarity": 1, "type": "guts",
        "chara_id": 1001, "chara": "Fixture", "nickname": "", "effects": null
    }));
    files.insert("cards.json".into(), serde_json::to_vec(&cards).unwrap());
    uma_brain::game_data::GameData::decode(&files).unwrap()
}
