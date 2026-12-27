//! Finds the MuMu install folder from the MuMu programs that run.

use std::path::{Path, PathBuf};

use crate::mumu_manager::find_mumu_manager;

/// The install folder of a running MuMu, once it is seen to hold MuMuManager.exe.
pub fn running_mumu_root() -> Option<PathBuf> {
    program_paths("mumu").iter().find_map(|exe| install_root(exe))
}

/// The outermost folder counts, since every device engine has a shell folder of its own.
fn install_root(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().skip(1).filter(|dir| find_mumu_manager(dir).is_some()).last().map(Path::to_owned)
}

/// Paths of the running programs whose file name starts with `prefix`, in any case.
/// A program of another user or of the system may refuse to tell its path.
#[cfg(windows)]
fn program_paths(prefix: &str) -> Vec<PathBuf> {
    win32::processes()
        .into_iter()
        .filter(|(_, name)| name.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()))
        .filter_map(|(pid, _)| win32::program_path(pid))
        .collect()
}

#[cfg(not(windows))]
fn program_paths(_prefix: &str) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
mod win32 {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    const TH32CS_SNAPPROCESS: u32 = 2;
    const INVALID_HANDLE_VALUE: isize = -1;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    /// The longest path Windows accepts.
    const MAX_PATH_UNITS: u32 = 32_768;

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        default_heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
        fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry) -> i32;
        fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(h_process: *mut c_void, dw_flags: u32, lp_exe_name: *mut u16, lpdw_size: *mut u32) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    pub(super) fn processes() -> Vec<(u32, String)> {
        let mut found = Vec::new();
        let mut entry = ProcessEntry {
            size: size_of::<ProcessEntry>() as u32,
            usage: 0, pid: 0, default_heap: 0, module: 0, threads: 0, parent: 0, priority: 0, flags: 0,
            exe: [0; 260],
        };
        // SAFETY: `entry` is a PROCESSENTRY32W with its size set and outlives every call. The
        // snapshot handle is checked before use and closed once.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot as isize == INVALID_HANDLE_VALUE {
                return found;
            }
            let mut more = Process32FirstW(snapshot, &raw mut entry);
            while more != 0 {
                let len = entry.exe.iter().position(|&c| c == 0).unwrap_or(entry.exe.len());
                found.push((entry.pid, String::from_utf16_lossy(&entry.exe[..len])));
                more = Process32NextW(snapshot, &raw mut entry);
            }
            CloseHandle(snapshot);
        }
        found
    }

    pub(super) fn program_path(pid: u32) -> Option<PathBuf> {
        let mut size = MAX_PATH_UNITS;
        let mut path = vec![0u16; size as usize];
        // SAFETY: The handle is checked and closed once. `size` holds the length of `path`, and
        // on success the number of units written to it.
        let ok = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &raw mut size);
            CloseHandle(process);
            ok
        };
        (ok != 0).then(|| OsString::from_wide(&path[..size as usize]).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_install_folder_is_the_outermost_one_with_a_manager() {
        let base = std::env::temp_dir().join(format!("curren-mumu-root-{}", std::process::id()));
        let root = base.join("MuMuPlayer-12.0");
        let engine = root.join("nx_device").join("12.0");
        for dir in [root.join("nx_main"), engine.join("shell")] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("MuMuManager.exe"), "").unwrap();
        }
        assert_eq!(install_root(&root.join("nx_main").join("MuMuNxMain.exe")), Some(root.clone()));
        assert_eq!(install_root(&engine.join("shell").join("MuMuNxDevice.exe")), Some(root));
        assert_eq!(install_root(&base.join("Hypervisor").join("MuMuVMMHeadless.exe")), None);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_running_program_is_found_by_the_start_of_its_name() {
        let own = std::env::current_exe().unwrap();
        let name = own.file_stem().unwrap().to_str().unwrap().to_ascii_uppercase();
        let same = |p: &PathBuf| p.file_name() == own.file_name() && p.is_file();
        assert!(program_paths(&name).iter().any(same));
        assert!(!program_paths("no such program").iter().any(same));
    }
}
