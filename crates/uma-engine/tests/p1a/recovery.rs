use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use uma_core::{DeviceError, DeviceInfo, DevicePort};

#[derive(Default)]
pub(crate) struct RecoveryDevice {
    pub(crate) taps: AtomicUsize,
    pub(crate) launches: AtomicUsize,
    pub(crate) launch_fails: std::sync::atomic::AtomicBool,
    pub(crate) may_swipe: std::sync::atomic::AtomicBool,
}

impl DevicePort for RecoveryDevice {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "mock".into(),
            instance_index: 0,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        Err(DeviceError::NotConnected)
    }
    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        Ok((tests::frame_fill(1, 32), false))
    }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.taps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        assert!(self.may_swipe.load(Ordering::Relaxed), "unexpected swipe");
        Ok(())
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        panic!("unexpected key")
    }
    fn relaunch_app(&self, package: &str) -> Result<(), DeviceError> {
        assert!(package.is_empty());
        if self.launch_fails.load(Ordering::Relaxed) {
            return Err(DeviceError::NotConnected);
        }
        self.launches.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[test]
fn startup_before_first_snapshot_still_observes_pixel_freeze() {
    let mut monitor = RecoveryMonitor::default();
    let f = tests::frame_fill(1, 77);
    for (ms, expected) in [(0, false), (89999, false), (90000, true)] {
        assert_eq!(
            monitor.observe_ops_frame(true, &f, SceneId::Unknown, None, false, ms),
            expected
        );
    }
}
