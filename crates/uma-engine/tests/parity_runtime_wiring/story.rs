use super::*;

#[derive(Default)]
pub(super) struct StoryDevice(pub(super) Mutex<Vec<(i32, i32)>>);

impl DevicePort for StoryDevice {
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.0.lock().unwrap().push((x, y));
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }
}
