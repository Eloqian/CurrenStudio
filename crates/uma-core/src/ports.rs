//! Port trait abstractions implemented by adapter crates and consumed by uma-engine.

use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;

use crate::types::{ActionIntent, Frame};

#[derive(Debug, Error)]
pub enum DeviceError {
    /// The backend rejected the action before any DOWN could reach the device.
    #[error("device input rejected before contact: {0}")]
    PreContactRejected(String),
    #[error("device input cancelled")]
    InputCancelled,
    #[error("device not connected")]
    NotConnected,
    #[error("FFI / SDK call failed in {op}: code={code}")]
    SdkError { op: &'static str, code: i32 },
    #[error("invalid argument or buffer size: {0}")]
    InvalidInput(String),
    #[error("system / IO error: {0}")]
    Io(String),
}

impl DeviceError {
    pub fn is_definitive_pre_contact(&self) -> bool {
        matches!(self, Self::PreContactRejected(_))
    }
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub backend: String,
    pub instance_index: i32,
    pub display_id: i32,
    pub dll_path: Option<String>,
    pub dll_sha256: Option<String>,
}

/// Maximum continuous stationary contact accepted by the input backend.
pub const MAX_LONG_PRESS_MS: u32 = 6_000;

/// Abstract emulator/device boundary. Implementations live in `uma-device`.
pub trait DevicePort: Send + Sync {
    fn device_info(&self) -> DeviceInfo;
    fn capture_frame(&self) -> Result<Frame, DeviceError>;
    /// A false trust flag restricts this capture to preview and telemetry.
    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        self.capture_frame().map(|frame| (frame, true))
    }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError>;
    /// Start a continuous contact on the verified surface of this frame.
    fn touch_down_frame_px(&self, _frame_id: u64, _x: i32, _y: i32) -> Result<(), DeviceError> {
        Err(DeviceError::PreContactRejected("continuous contact unsupported".into()))
    }
    /// Release the original contact even if capture has failed or changed displays.
    fn touch_up_device_px(&self) -> Result<(), DeviceError> {
        Err(DeviceError::Io("continuous contact unsupported".into()))
    }
    fn swipe_device_px(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration_ms: u32,
    ) -> Result<(), DeviceError>;
    fn long_press_device_px(
        &self,
        x: i32,
        y: i32,
        duration_ms: u32,
    ) -> Result<(), DeviceError> {
        self.swipe_device_px(x, y, x, y, duration_ms)
    }
    /// Multi-display backends bind the touch to the capture that produced the decision.
    fn dispatch_frame_input(
        &self,
        _frame_id: u64,
        intent: &ActionIntent,
        cancelled: &AtomicBool,
    ) -> Result<(), DeviceError> {
        if cancelled.load(Ordering::Acquire) {
            return Err(DeviceError::PreContactRejected("input cancelled".into()));
        }
        match *intent {
            ActionIntent::Tap { x, y, .. } | ActionIntent::ConsumableTap { x, y, .. } => {
                self.tap_device_px(x, y)
            }
            ActionIntent::Swipe { x1, y1, x2, y2, duration_ms, .. } => {
                self.swipe_device_px(x1, y1, x2, y2, duration_ms)
            }
            ActionIntent::LongPress { x, y, duration_ms, .. } => {
                self.long_press_device_px(x, y, duration_ms)
            }
            ActionIntent::Wait { .. } | ActionIntent::Stop { .. } => Ok(()),
        }
    }
    fn press_key(&self, android_keycode: i32) -> Result<(), DeviceError>;
    /// Only a verified, connected package and a supported profile may close.
    fn verified_close_target(&self) -> Option<(i32, String, i32)> {
        None
    }
    fn close_connected_app(&self) -> Result<(), DeviceError> {
        Err(DeviceError::PreContactRejected("app close unsupported by backend".into()))
    }
    fn relaunch_app(&self, _package: &str) -> Result<(), DeviceError> {
        Err(DeviceError::Io("relaunch_app unsupported by backend".into()))
    }
    /// Whether `restart_emulator` can restart the connected instance.
    fn restarts_emulator(&self) -> bool {
        false
    }
    /// Shut the connected instance down, start it again and connect to it. This takes minutes, and
    /// captures fail meanwhile. It ends early, and starts nothing more, once `wanted` turns false.
    fn restart_emulator(&self, _wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        Err(DeviceError::Io("restart_emulator unsupported by backend".into()))
    }
}

/// Attaches newly spawned child PIDs to an OS-owned lifetime boundary (e.g. Win32 Job Object).
pub trait ProcessJobBinder: Send + Sync {
    fn attach_pid(&self, pid: u32) -> Result<(), String>;
}
