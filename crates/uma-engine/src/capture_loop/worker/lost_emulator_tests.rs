//! The emulator closes or crashes, so the capture call fails and no picture can ask for anything.
use super::*;
use crate::runtime_loop::recovery::CaptureLoss::{Failed, Untrusted};
use uma_core::{DeviceError, DeviceInfo, InputLease};

#[test]
fn transient_owner_loss_never_survives_recovery_or_a_handoff() {
    let mut loss = OwnerLoss::default();
    let start = Instant::now();
    let mut seen = |generation, id, ms| loss.confirmed(generation, id, start + Duration::from_millis(ms));
    // The race entry briefly loses its package surface and then returns.
    assert!(!seen(1, Some(10), 0));
    assert!(!seen(1, None, 50));
    assert!(!seen(1, Some(12), 2_000));
    assert!(!seen(2, Some(13), 4_000));
    assert!(!seen(2, Some(14), 4_950));
    assert!(!seen(2, Some(14), 5_000));
    assert!(!seen(2, Some(13), 5_010));
    assert!(seen(2, Some(15), 5_020));
    // A stopped session or a capture error ends this sequence too.
    assert!(!seen(2, None, 5_030));
    assert!(!seen(2, Some(16), 8_000));
}

struct Emulator { restarts: std::sync::mpsc::Sender<()>, can_restart: bool }

impl DevicePort for Emulator {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo { backend: "mock".into(), instance_index: 2, display_id: 0, dll_path: None, dll_sha256: None }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { Err(DeviceError::NotConnected) }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> { unreachable!() }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { unreachable!() }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { unreachable!() }
    fn restarts_emulator(&self) -> bool { self.can_restart }
    fn restart_emulator(&self, _: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        self.restarts.send(()).unwrap();
        Ok(())
    }
}

/// Plays losses at these seconds. Returns the restarts and whether the session still runs.
fn play(can_restart: bool, auto_relaunch_game: bool, losses: &[(CaptureLoss, u64)]) -> (usize, bool) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut cfg = uma_core::AppConfig::default();
    cfg.ops.auto_relaunch_game = auto_relaunch_game;
    let svc = EngineService::new(cfg);
    let (restarts, seen) = std::sync::mpsc::channel();
    let journal = std::env::temp_dir().join(format!("uma-lost-emulator-{}-{}.jsonl", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    svc.attach_device(Arc::new(Emulator { restarts, can_restart }), &journal).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.runtime.lock().unwrap().recovery.bind_emulator(can_restart);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    let ctx = svc.capture_worker_context();
    let (start, mut count) = (Instant::now(), 0);
    for &(loss, seconds) in losses {
        ctx.capture_health(Some(loss), start + Duration::from_secs(seconds));
        // A fast device may already be back. Count its calls, not sightings of the in-flight flag.
        let deadline = Instant::now() + Duration::from_secs(10);
        while svc.runtime.lock().unwrap().recovery.emulator_restarting() {
            assert!(Instant::now() < deadline, "mock restart did not finish");
            std::thread::yield_now();
        }
        for () in seen.try_iter() {
            count += 1;
            assert!(matches!(svc.snapshot().latest_flow_intent,
                Some(uma_core::ActionIntent::Wait { reason, .. }) if reason == "restart the emulator"));
        }
    }
    let running = *svc.run_status.read().unwrap() == SessionRunStatus::Running;
    drop((ctx, svc));
    std::fs::remove_file(journal).unwrap();
    (count, running)
}

#[test]
fn a_capture_that_fails_for_90_seconds_restarts_the_emulator_once() {
    assert_eq!(play(true, true, &[(Failed, 0), (Failed, 89)]), (0, true));
    assert_eq!(play(true, true, &[(Failed, 0), (Failed, 90)]), (1, true));
    // The new emulator gives no picture either.
    assert_eq!(play(true, true, &[(Failed, 0), (Failed, 90), (Failed, 91), (Failed, 180)]), (1, true));
    assert_eq!(play(true, true, &[(Failed, 0), (Failed, 90), (Failed, 91), (Failed, 181)]), (1, false));
}

#[test]
fn pictures_without_the_game_and_missing_permission_pause_as_before() {
    assert_eq!(play(true, true, &[(Untrusted, 0), (Untrusted, 90)]), (0, false));
    assert_eq!(play(true, false, &[(Failed, 0), (Failed, 90)]), (0, false));
    assert_eq!(play(false, true, &[(Failed, 0), (Failed, 90)]), (0, false));
    // The launcher came first, so the failing call has its own 90 seconds.
    let gone = [(Untrusted, 0), (Failed, 60), (Failed, 100), (Failed, 150)];
    assert_eq!((play(true, true, &gone[..3]), play(true, true, &gone)), ((0, true), (1, true)));
}
