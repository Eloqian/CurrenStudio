//! Isolated Win32 Job Object FFI binding (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and normal priority).
//!
//! Ensures resident solver subprocesses spawned by Curren Studio terminate automatically
//! if the parent exits unexpectedly, without ever enumerating or killing external processes. The search program lowers its own
//! priority. On a busy computer it then gets no processor time, and the job does not allow that.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};

use uma_core::ProcessJobBinder;

#[cfg(windows)]
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
#[cfg(windows)]
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
#[cfg(windows)]
const JOB_OBJECT_LIMIT_PRIORITY_CLASS: u32 = 0x0000_0020;
#[cfg(windows)]
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
#[cfg(windows)]
const PROCESS_TERMINATE: u32 = 0x0001;
#[cfg(windows)]
const PROCESS_SET_QUOTA: u32 = 0x0100;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(lp_job_attributes: *const c_void, lp_name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
        h_job: *mut c_void,
        job_object_information_class: u32,
        lp_job_object_information: *const c_void,
        cb_job_object_information_length: u32,
    ) -> i32;
    fn OpenProcess(
        dw_desired_access: u32,
        b_inherit_handle: i32,
        dw_process_id: u32,
    ) -> *mut c_void;
    fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

/// Win32 Job Object configured with `KILL_ON_JOB_CLOSE` and a fixed normal priority.
#[derive(Debug)]
pub struct Win32JobObjectBinder {
    handle: usize,
}

impl Win32JobObjectBinder {
    pub fn new() -> Result<Self, String> {
        #[cfg(windows)]
        {
            // SAFETY: CreateJobObjectW and SetInformationJobObject initialize an anonymous kernel
            // job handle with stack-allocated JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
            unsafe {
                let job = CreateJobObjectW(null(), null());
                if job.is_null() {
                    return Err(format!("CreateJobObjectW failed: err={}", GetLastError()));
                }
                let mut info = JobObjectExtendedLimitInformation::default();
                info.basic_limit_information.limit_flags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                info.basic_limit_information.priority_class = NORMAL_PRIORITY_CLASS;
                let ok = SetInformationJobObject(
                    job,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&raw const info).cast::<c_void>(),
                    size_of::<JobObjectExtendedLimitInformation>() as u32,
                );
                if ok == 0 {
                    let err = GetLastError();
                    CloseHandle(job);
                    return Err(format!("SetInformationJobObject failed: err={err}"));
                }
                Ok(Self {
                    handle: job as usize,
                })
            }
        }
        #[cfg(not(windows))]
        {
            Ok(Self { handle: 0 })
        }
    }

    pub fn raw_handle(&self) -> *mut c_void {
        if self.handle == 0 {
            null_mut()
        } else {
            self.handle as *mut c_void
        }
    }
}

impl ProcessJobBinder for Win32JobObjectBinder {
    fn attach_pid(&self, pid: u32) -> Result<(), String> {
        #[cfg(windows)]
        {
            // SAFETY: Opens only the caller-owned PID, assigns it to our Job Object, and closes the process handle.
            unsafe {
                let proc_handle = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if proc_handle.is_null() {
                    return Err(format!("OpenProcess({pid}) failed: err={}", GetLastError()));
                }
                let ok = AssignProcessToJobObject(self.raw_handle(), proc_handle);
                let err = if ok == 0 { GetLastError() } else { 0 };
                CloseHandle(proc_handle);
                if ok == 0 {
                    return Err(format!(
                        "AssignProcessToJobObject({pid}) failed: err={err}"
                    ));
                }
                Ok(())
            }
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            Ok(())
        }
    }
}

impl Drop for Win32JobObjectBinder {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.handle != 0 {
            // SAFETY: Handle belongs solely to this Win32JobObjectBinder and is closed once on drop.
            unsafe {
                CloseHandle(self.raw_handle());
            }
            self.handle = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn extended_limit_info_matches_win64_abi_size() {
        assert_eq!(size_of::<JobObjectBasicLimitInformation>(), 64);
        assert_eq!(size_of::<IoCounters>(), 48);
        assert_eq!(size_of::<JobObjectExtendedLimitInformation>(), 144);
    }

    #[test]
    #[cfg(windows)]
    fn creates_job_object_and_attaches_owned_child() {
        let binder = Win32JobObjectBinder::new().expect("create Win32 job object");
        let mut child = Command::new("cmd.exe")
            .args(["/C", "timeout", "/T", "1", "/NOBREAK"])
            .spawn()
            .expect("spawn short cmd child");
        let pid = child.id();
        let attach_res = binder.attach_pid(pid);
        let _ = child.kill();
        let _ = child.wait();
        attach_res.expect("attach child PID to Job Object");
    }

    #[test]
    #[cfg(windows)]
    fn a_child_cannot_lower_its_own_priority() {
        use std::io::{BufRead, BufReader, Write};
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        let script = "$p = Get-Process -Id $PID; [void][Console]::ReadLine(); \
            try { $p.PriorityClass = 'BelowNormal' } catch {}; $p.Refresh(); $p.PriorityClass";
        let mut command = Command::new("powershell.exe");
        std::os::windows::process::CommandExt::creation_flags(&mut command, BELOW_NORMAL_PRIORITY_CLASS);
        let mut child = command.args(["-NoProfile", "-Command", script])
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let binder = Win32JobObjectBinder::new().unwrap();
        binder.attach_pid(child.id()).unwrap();
        writeln!(child.stdin.take().unwrap()).unwrap();
        let mut seen = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut seen).unwrap();
        let _ = child.wait();
        assert_eq!(seen.trim(), "Normal");
    }
}
