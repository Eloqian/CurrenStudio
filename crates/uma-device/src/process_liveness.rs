//! Win32 process creation-time identity & liveness checks (defeats Windows PID reuse).

use std::ffi::c_void;

use uma_core::DeviceError;

#[cfg(windows)]
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
#[cfg(windows)]
const STILL_ACTIVE: u32 = 259;
#[cfg(windows)]
const ERROR_ACCESS_DENIED: u32 = 5;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low_date_time: u32,
    high_date_time: u32,
}

impl FileTime {
    fn as_u64(self) -> u64 {
        (u64::from(self.high_date_time) << 32) | u64::from(self.low_date_time)
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn OpenProcess(
        dw_desired_access: u32,
        b_inherit_handle: i32,
        dw_process_id: u32,
    ) -> *mut c_void;
    fn GetProcessTimes(
        h_process: *mut c_void,
        lp_creation_time: *mut FileTime,
        lp_exit_time: *mut FileTime,
        lp_kernel_time: *mut FileTime,
        lp_user_time: *mut FileTime,
    ) -> i32;
    fn GetExitCodeProcess(h_process: *mut c_void, lp_exit_code: *mut u32) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

#[cfg(windows)]
fn query_creation_time(handle: *mut c_void) -> Result<u64, DeviceError> {
    let mut create = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    // SAFETY: Stack-allocated FILETIME structs passed to Win32 GetProcessTimes on a valid handle.
    let ok = unsafe {
        GetProcessTimes(
            handle,
            &raw mut create,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if ok == 0 {
        // SAFETY: Queries thread-local Win32 error code immediately after failure.
        let err = unsafe { GetLastError() };
        return Err(DeviceError::Io(format!("GetProcessTimes failed: err={err}")));
    }
    Ok(create.as_u64())
}

/// Returns the current process creation timestamp in Windows 100ns FILETIME ticks.
pub fn current_process_start_time_100ns() -> Result<u64, DeviceError> {
    #[cfg(windows)]
    {
        // SAFETY: GetCurrentProcess returns a pseudo-handle valid for GetProcessTimes and never closed.
        let handle = unsafe { GetCurrentProcess() };
        query_creation_time(handle)
    }
    #[cfg(not(windows))]
    {
        Ok(0)
    }
}

/// Returns `Ok(Some(start_100ns))` if `pid` is currently running, `Ok(None)` if exited or unopenable.
pub fn process_start_time_100ns(pid: u32) -> Result<Option<u64>, DeviceError> {
    if pid == 0 {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        // SAFETY: Opens process with minimal read-only query permission and always closes non-null handles.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                let err = GetLastError();
                if err == ERROR_ACCESS_DENIED {
                    return Err(DeviceError::Io(format!("OpenProcess({pid}) access denied")));
                }
                return Ok(None);
            }
            let mut exit_code: u32 = 0;
            let exit_ok = GetExitCodeProcess(handle, &raw mut exit_code);
            let time_res = if exit_ok != 0 && exit_code == STILL_ACTIVE {
                query_creation_time(handle).map(Some)
            } else {
                Ok(None)
            };
            CloseHandle(handle);
            time_res
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Ok(Some(0))
    }
}

/// Checks whether `pid` is still alive AND shares `expected_start_time_100ns` (defeating PID reuse).
pub fn is_process_alive_with_start_time(pid: u32, expected_start_time_100ns: u64) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(windows)]
    {
        // SAFETY: Minimal query handle check; access-denied errors fail closed (alive) to avoid lock theft.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut exit_code: u32 = 0;
            let exit_ok = GetExitCodeProcess(handle, &raw mut exit_code);
            let alive = if exit_ok != 0 && exit_code == STILL_ACTIVE {
                query_creation_time(handle)
                    .map(|actual| actual == expected_start_time_100ns)
                    .unwrap_or(false)
            } else {
                false
            };
            CloseHandle(handle);
            alive
        }
    }
    #[cfg(not(windows))]
    {
        let _ = expected_start_time_100ns;
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}
