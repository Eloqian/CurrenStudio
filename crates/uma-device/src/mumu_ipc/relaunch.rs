use std::path::{Path, PathBuf};
use std::sync::{PoisonError, atomic::Ordering};

use super::{DeviceError, MuMuIpcSession, NemuApi};
use crate::mumu_app::{instance_info, instance_manager, instance_power, relaunch_mumu_app, relaunch_target};
use crate::mumu_restart::{Manager, Restart};

struct MuMuManager(PathBuf);

impl Manager for MuMuManager {
    fn info(&self, index: &str) -> Result<Vec<u8>, DeviceError> {
        instance_info(&self.0, index)
    }

    fn power(&self, index: &str, action: &str) -> Result<(), DeviceError> {
        instance_power(&self.0, index, action)
    }
}

pub(super) fn open_handle(api: &NemuApi, mumu_root: &Path, instance_index: i32) -> Result<i32, DeviceError> {
    let mut wide_root: Vec<u16> = mumu_root.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide_root` is null-terminated UTF-16 valid for the duration of nemu_connect.
    let handle = unsafe { (api.connect)(wide_root.as_mut_ptr(), instance_index) };
    if handle == 0 {
        return Err(DeviceError::SdkError { op: "nemu_connect", code: handle });
    }
    Ok(handle)
}

impl MuMuIpcSession {
    /// Every capture and input fails from here until another handle is open.
    pub(super) fn close_handle(&self) {
        let handle = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = super::DevicePort::touch_up_device_px(self);
            state.captured = None;
            self.handle.swap(0, Ordering::AcqRel)
        };
        if handle != 0 {
            // SAFETY: Calls read the handle under the session or the contact lock. Both were taken
            // above, so none still uses this one, and the swap leaves it to one caller.
            unsafe { (self.api.disconnect)(handle) };
        }
    }

    pub(super) fn can_restart(&self) -> bool {
        instance_manager(&self.dll_path).is_ok()
    }

    /// The new process has a new pipe, so the old handle is of no use to it.
    pub(super) fn restart_connected(&self, wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        self.restart_with(&MuMuManager(instance_manager(&self.dll_path)?), wanted)
    }

    pub(super) fn restart_with(&self, manager: &impl Manager, wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        Restart::new(manager, self.instance_index, wanted).run(
            || self.close_handle(),
            || {
                let handle = open_handle(&self.api, &self.mumu_root, self.instance_index)?;
                self.handle.store(handle, Ordering::Release);
                Ok(())
            },
        )
    }

    pub(super) fn close_target(&self) -> Option<(i32, String, i32)> {
        let package = relaunch_target(&self.app_package, Some(self.app_cloned_index), "").ok()?;
        let captured = self.state.lock().ok()?.captured?;
        captured.verified_package_surface.then(|| (self.instance_index, package.into(), self.app_cloned_index))
    }

    pub(super) fn close_connected(&self) -> Result<(), DeviceError> {
        let package = relaunch_target(&self.app_package, Some(self.app_cloned_index), "")?;
        let mut state = self.state.lock().map_err(|_| DeviceError::Io("session mutex poisoned".into()))?;
        self.input_display(&mut state, None)?;
        state.captured = None;
        crate::mumu_app::close_mumu_app(&self.dll_path, self.instance_index, package)
    }

    pub(super) fn relaunch_connected(&self, requested: &str) -> Result<(), DeviceError> {
        let package = relaunch_target(&self.app_package, Some(self.app_cloned_index), requested)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| DeviceError::Io("session mutex poisoned".into()))?;
        // Even a failed launch may already have destroyed the captured surface.
        state.captured = None;
        relaunch_mumu_app(&self.dll_path, self.instance_index, package)
    }
}
