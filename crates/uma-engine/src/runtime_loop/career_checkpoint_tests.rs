//! End-to-end restart through the idle frame bridge, fresh committer and UAF observations.
mod diagnostics;
mod gap;
mod reopen;
mod restart;
mod resume;
mod skills;
mod uaf;

use crate::{EngineService, ObservedControls};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use uma_core::{AppConfig, Frame, PixelFormat, SceneId, ViewportMapper};
use uma_vision::{ObservedDeckSlot, ObservedTileDetail, VisionTurnObservation};

const IDS: [u32; 6] = [30160, 30161, 30141, 30178, 30173, 30175];
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = std::env::current_exe().unwrap().with_file_name(format!(
            "career-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("vision_career_checkpoint.json")
    }

    fn engine(&self) -> EngineService {
        let engine = EngineService::new(AppConfig::default());
        engine.set_vision_checkpoint_dir(&self.0);
        engine
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hud(turn: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(VisionTurnObservation {
            turn: Some(turn),
            vital_pct: Some(75.),
            mood: Some(3),
            skill_pt: Some(150),
            five_status: [180, 138, 204, 102, 117].map(Some),
            ..Default::default()
        }),
        observed_caps: Some([1609, 1632, 1548, 1500, 1300]),
        illness: Some(false),
        ..Default::default()
    }
}

fn feed(e: &EngineService, scene: SceneId, tag: Option<u16>, controls: ObservedControls) {
    static FRAME: AtomicU64 = AtomicU64::new(1);
    let n = FRAME.fetch_add(1, Ordering::Relaxed);
    let f = Frame {
        frame_id: n,
        captured_at_ms: n,
        width: 90,
        height: 160,
        format: PixelFormat::Rgba8,
        bytes: vec![242; 90 * 160 * 4].into(),
    };
    e.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
    e.runtime_bridge().step_observation_with_hint(
        &f,
        &ViewportMapper::from_size(90, 160).unwrap(),
        true,
        None,
        n,
        Some((scene, tag)),
    );
}

fn prep() -> ObservedControls {
    ObservedControls {
        observed_uma_id: Some(100201),
        deck_slots: Some(std::array::from_fn(|slot| ObservedDeckSlot {
            slot,
            card_id: Some(IDS[slot]),
            limit_break: Some([2, 4, 4, 3, 4, 4][slot]),
            live_vector: Some(vec![1.; 768]),
        })),
        prep_confirm_aptitudes: Some(uma_core::ObservedFullAptitudes {
            surface: [Some(6), Some(0)],
            distance: [6, 6, 6, 2].map(Some),
            strategy: [6, 4, 2, 0].map(Some),
        }),
        ..Default::default()
    }
}

fn sweep(e: &EngineService) {
    let mut rt = e.runtime.lock().unwrap();
    for slot in 0..5 {
        let detail = ObservedTileDetail {
            slot,
            stat_gains: [Some(3); 5],
            skill_pt_gain: Some(6),
            fail_rate: Some(0),
            facility_level: Some(1),
            vital_delta_pct: Some(-15.),
            ..Default::default()
        };
        rt.vision_tracker
            .record_swept_tile(slot, detail, None, Default::default());
    }
}

fn save(dir: &Temp, turn: u16) -> String {
    let e = dir.engine();
    feed(&e, SceneId::PrepConfirm, None, prep());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    {
        let mut rt = e.runtime.lock().unwrap();
        let v = &mut rt.vision_tracker;
        v.card_bonds = [24, 27, 27, 39, 36, 17, 0, 0, 8].map(Some);
        v.max_vital = Some(100);
        v.permanent_levels = [Some(1); 5];
    }
    feed(&e, SceneId::CultivationLobby, None, hud(turn));
    sweep(&e);
    feed(&e, SceneId::CultivationLobby, None, hud(turn));
    let raw = fs::read_to_string(dir.file()).unwrap();
    for key in [
        "live_vector",
        "swept_mask",
        "tiles",
        "bundle",
        "run_id",
        "commit_seq",
        "source_epoch",
    ] {
        assert!(!raw.contains(key), "{key}");
    }
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&raw).unwrap()["last_turn"],
        turn
    );
    e.snapshot().game.unwrap().identity.run_id
}

#[test]
fn same_turn_restart_rebinds_grades_and_requires_a_fresh_sweep() {
    let dir = Temp::new();
    let previous = save(&dir, 3);
    let e = dir.engine();
    e.reset_capture_instance(&AppConfig::default());
    feed(&e, SceneId::Home, None, Default::default());
    feed(&e, SceneId::Training, None, Default::default());
    assert_eq!(e.runtime.lock().unwrap().vision_tracker.uma_id, None);
    assert!(dir.file().exists());
    feed(&e, SceneId::Training, None, hud(3));
    let game = e.snapshot().game.unwrap();
    assert_ne!(previous, game.identity.run_id);
    {
        let rt = e.runtime.lock().unwrap();
        let v = &rt.vision_tracker;
        assert_eq!(v.uma_id, Some(100201));
        assert!(v.started_from_turn1);
        assert_eq!(v.card_bonds, [24, 27, 27, 39, 36, 17, 0, 0, 8].map(Some));
        assert_eq!(v.permanent_levels, [Some(1); 5]);
        assert_eq!(v.max_vital, Some(100));
        assert_eq!(
            v.deck_slots.clone().map(|s| { let slot = s.unwrap(); slot.card_id.unwrap() * 10 + u32::from(slot.limit_break.unwrap()) }),
            [301602, 301614, 301414, 301783, 301734, 301754]
        );
        assert!(
            v.deck_slots
                .iter()
                .flatten()
                .all(|s| s.live_vector.is_none())
        );
        assert_eq!(v.verified_alarms_used_in_run(), Some(0));
        let b = v.bundle.as_ref().unwrap();
        assert_eq!(b.swept_mask, 0);
        assert!(b.tiles.iter().all(Option::is_none));
        assert!(!b.sweep_complete);
        let a = rt.aptitudes.current().unwrap();
        assert_eq!(a.run_id, game.identity.run_id);
        assert_eq!(a.grades, prep().prep_confirm_aptitudes.unwrap());
    }
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    feed(&e, SceneId::Training, None, hud(3));
    sweep(&e);
    assert!(e.runtime.lock().unwrap().vision_tracker.bundle.as_ref().unwrap().sweep_complete);

}

#[test]
fn a_legacy_checkpoint_keeps_all_eight_bonds_and_no_unseen_ryoka_bond() {
    let dir = Temp::new();
    save(&dir, 3);
    let mut old: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    assert_eq!(old.as_object_mut().unwrap().remove("ryoka_npc_bond").unwrap(), 8);
    fs::write(dir.file(), old.to_string()).unwrap();

    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(3));
    let rt = e.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.card_bonds[..8], [24, 27, 27, 39, 36, 17, 0, 0].map(Some));
    assert_eq!(rt.vision_tracker.card_bonds[8], None);
    assert!(!dir.file().with_extension("json.bak").exists());
}

#[test]
fn unseen_turn_keeps_what_was_read_but_not_the_alarms() {
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    feed(&e, SceneId::EventChoice, None, hud(4));
    let rt = e.runtime.lock().unwrap();
    let v = &rt.vision_tracker;
    assert_eq!(v.uma_id, Some(100201));
    assert!(v.deck_slots.iter().all(Option::is_some));
    assert_eq!(v.card_bonds, [24, 27, 27, 39, 36, 17, 0, 0, 8].map(Some));
    assert_eq!((v.permanent_levels, v.max_vital), ([Some(1); 5], Some(100)));
    assert_eq!(v.uaf.history.last_turn_not_train, None);
    assert_eq!(v.verified_alarms_used_in_run(), None);
    assert!(rt.aptitudes.current().is_some());
}

#[test]
fn incompatible_scope_never_restores_or_replays_an_old_file() {
    for (saved, live, other_instance) in [
        (12, 1, false),
        (3, 3, true),
    ] {
        let dir = Temp::new();
        save(&dir, saved);
        let mut cfg = AppConfig::default();
        if other_instance {
            cfg.device.instance_index += 1;
        }
        let e = EngineService::new(cfg);
        e.set_vision_checkpoint_dir(&dir.0);
        feed(&e, SceneId::CultivationLobby, None, hud(live));
        assert!(e.runtime.lock().unwrap().vision_tracker.uma_id.is_none());
        assert!(!dir.file().exists());
    }
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    let mut c = hud(3);
    c.observed_uma_id = Some(100101);
    feed(&e, SceneId::Training, None, c);
    let rt = e.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.uma_id, Some(100101));
    assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
    assert!(rt.aptitudes.current().is_none());
}

#[test]
fn completion_and_confirmed_rewind_discard_saved_progress() {
    for (scene, tag) in [
        (SceneId::FactorResult, None),
        (SceneId::RaceResult, Some(0xF001)),
    ] {
        let dir = Temp::new();
        save(&dir, 3);
        let e = dir.engine();
        feed(&e, scene, tag, Default::default());
        assert!(!dir.file().exists());
    }
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(3));
    feed(&e, SceneId::Training, None, hud(1));
    assert!(dir.file().exists());
    feed(&e, SceneId::Training, None, hud(1));
    assert!(!dir.file().exists());
    feed(&e, SceneId::PrepConfirm, None, prep());
    assert!(!dir.file().exists());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    assert!(dir.file().exists());
    e.runtime
        .lock()
        .unwrap()
        .vision_tracker
        .note_run_completed();
    assert!(!dir.file().exists());
}

#[test]
fn identical_frames_do_not_replace_the_checkpoint() {
    let dir = Temp::new();
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    assert!(!dir.file().exists());
    feed(&e, SceneId::PrepConfirm, None, prep());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::File::options()
        .write(true)
        .open(dir.file())
        .unwrap()
        .set_modified(old)
        .unwrap();
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    assert_eq!(fs::metadata(dir.file()).unwrap().modified().unwrap(), old);
    feed(&e, SceneId::CultivationLobby, None, hud(2));
    assert_ne!(fs::metadata(dir.file()).unwrap().modified().unwrap(), old);
}

#[test]
fn corrupt_wrong_version_and_invalid_fields_are_set_aside_on_load() {
    let dir = Temp::new();
    save(&dir, 3);
    let valid: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    let mut missing_stats = valid.clone();
    missing_stats.as_object_mut().unwrap().remove("hud_stats");
    let mut cases = vec!["{".to_owned(), "null".to_owned(), missing_stats.to_string()];
    let mut invalid_sports = valid.clone();
    invalid_sports["levels_before_gap"] = serde_json::to_value([101; 15]).unwrap();
    cases.push(invalid_sports.to_string());
    for (path, n) in [
        ("/version", 2),
        ("/deck_slots/0/slot", 5),
        ("/deck_slots/1/limit_break", 7),
        ("/permanent_levels/1", 127),
        ("/aptitudes/grades/surface/1", 8),
        ("/card_bonds/0", 101),
        ("/ryoka_npc_bond", 101),
        ("/last_turn", 0),
        ("/last_turn", 79),
    ] {
        let mut record = valid.clone();
        *record.pointer_mut(path).unwrap() = n.into();
        cases.push(record.to_string());
    }
    for raw in cases {
        fs::write(dir.file(), &raw).unwrap();
        let e = dir.engine();
        assert!(!dir.file().exists());
        assert_eq!(fs::read_to_string(dir.file().with_extension("json.bak")).unwrap(), raw);
        feed(&e, SceneId::CultivationLobby, None, hud(3));
        assert!(e.runtime.lock().unwrap().vision_tracker.uma_id.is_none());
    }
}

#[test]
fn abandoned_prep_never_restores_deck_or_grades_for_same_trainee() {
    for trainee in [Some(100201), Some(100101), None] {
        let dir = Temp::new();
        save(&dir, 12);
        feed(&dir.engine(), SceneId::PrepConfirm, None, prep());
        // Different supports and parents change the stats. The new deck and
        // grades have never been observed, even when the same trainee returns.
        let restarted = dir.engine();
        let mut other = hud(1);
        other.observed_uma_id = trainee;
        other.hud_turn.as_mut().unwrap().five_status = [197, 122, 188, 111, 109].map(Some);
        feed(&restarted, SceneId::CultivationLobby, None, other);
        let rt = restarted.runtime.lock().unwrap();
        assert_eq!(rt.vision_tracker.uma_id, trainee);
        assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
        assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
        assert!(rt.aptitudes.current().is_none());
    }
}

#[test]
fn prep_stays_in_memory_until_first_hud_then_resumes_at_turn_one() {
    let dir = Temp::new();
    let e = dir.engine();
    feed(&e, SceneId::PrepConfirm, None, prep());
    let check_setup = |e: &EngineService| {
        let rt = e.runtime.lock().unwrap();
        let v = &rt.vision_tracker;
        assert_eq!(v.uma_id, Some(100201));
        assert_eq!(
            v.deck_slots.each_ref().map(|s| s.as_ref().unwrap().card_id),
            IDS.map(Some)
        );
        assert_eq!(
            v.deck_slots.clone().map(|s| { let slot = s.unwrap(); slot.card_id.unwrap() * 10 + u32::from(slot.limit_break.unwrap()) }),
            [301602, 301614, 301414, 301783, 301734, 301754]
        );
        assert_eq!(
            rt.aptitudes.current().unwrap().grades,
            prep().prep_confirm_aptitudes.unwrap()
        );
    };
    check_setup(&e);
    assert!(!dir.file().exists());
    let mut partial = hud(1);
    partial.hud_turn.as_mut().unwrap().five_status = [None; 5];
    feed(&e, SceneId::CultivationLobby, None, partial);
    assert!(!dir.file().exists());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    check_setup(&e);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    assert_eq!(saved["last_turn"], 1);
    assert_eq!(
        saved["hud_stats"],
        serde_json::json!([180, 138, 204, 102, 117])
    );

    drop(e);
    let restarted = dir.engine();
    feed(&restarted, SceneId::CultivationLobby, None, hud(1));
    check_setup(&restarted);
}

#[test]
fn different_visible_trainee_before_hud_vetoes_pending_restore() {
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    let panel = ObservedControls {
        observed_uma_id: Some(100101),
        ..Default::default()
    };
    feed(&e, SceneId::SystemModal, None, panel);
    assert!(!dir.file().exists());
    feed(&e, SceneId::Training, None, hud(3));
    let rt = e.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.uma_id, Some(100101));
    assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
}

#[test]
fn idle_resume_revalidates_grades_and_alarms_after_start() {
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(3));
    assert!(e.runtime.lock().unwrap().aptitudes.current().is_some());
    e.set_run_status(crate::SessionRunStatus::Running);
    assert!(e.runtime.lock().unwrap().aptitudes.current().is_none());
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    let rt = e.runtime.lock().unwrap();
    assert_eq!(
        rt.aptitudes.current().unwrap().grades,
        prep().prep_confirm_aptitudes.unwrap()
    );
    assert_eq!(rt.vision_tracker.verified_alarms_used_in_run(), Some(0));
    assert_eq!(rt.vision_tracker.uma_id, Some(100201));
}

#[test]
fn later_status_identity_cannot_relabel_restored_deck() {
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(3));
    assert!(e.runtime.lock().unwrap().vision_tracker.deck_slots.iter().all(Option::is_some));
    let panel = ObservedControls {
        observed_uma_id: Some(100101),
        ..Default::default()
    };
    feed(&e, SceneId::SystemModal, None, panel);
    let rt = e.runtime.lock().unwrap();
    assert_eq!(rt.vision_tracker.uma_id, Some(100101));
    assert!(rt.vision_tracker.deck_slots.iter().all(Option::is_none));
    assert!(rt.aptitudes.current().is_none());
    assert!(!dir.file().exists());
}

/// The emulator was restarted, or the player pressed connect again, in the middle of a career.
#[test]
fn a_new_connection_keeps_the_career_that_goes_on() {
    let dir = Temp::new();
    save(&dir, 3);
    let e = dir.engine();
    let known = || {
        let rt = e.runtime.lock().unwrap();
        (rt.vision_tracker.uma_id, rt.vision_tracker.deck_slots.iter().flatten().count(), rt.vision_tracker.card_bonds[0])
    };
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    assert_eq!(known(), (Some(100201), 6, Some(24)));
    e.reset_capture_instance(&AppConfig::default());
    assert_eq!(known(), (None, 0, None));
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    assert_eq!(known(), (Some(100201), 6, Some(24)));
    // Another career does not have these numbers.
    e.reset_capture_instance(&AppConfig::default());
    let mut other = hud(3);
    other.hud_turn.as_mut().unwrap().five_status = [60; 5].map(Some);
    feed(&e, SceneId::CultivationLobby, None, other);
    assert_eq!(known(), (None, 0, None));
}
