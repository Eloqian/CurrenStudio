use super::*;
use std::thread;

#[test]
fn pause_and_shutdown_signal_contact_before_waiting_for_frame_step() {
    for pause in [true, false] {
        let svc = EngineService::new(Default::default());
        svc.set_run_status(SessionRunStatus::Running);
        thread::scope(|scope| {
            let frame_step = svc.frame_step.lock().unwrap();
            let authority = svc.committer.read().unwrap();
            scope.spawn(|| {
                if pause {
                    svc.set_run_status(SessionRunStatus::paused("operator"));
                } else {
                    svc.shutdown_workers();
                }
            });
            let deadline = Instant::now() + Duration::from_secs(2);
            while !authority.cancel_input.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::yield_now();
            }
            let cancelled = authority.cancel_input.load(Ordering::Acquire);
            drop(authority);
            drop(frame_step);
            assert!(cancelled);
        });
    }
}
