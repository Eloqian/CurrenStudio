pub mod adb_fallback;
pub mod atomic_fs;
mod background_command;
pub mod mumu_app;
pub mod mumu_display_id;
pub mod mumu_ipc;
pub mod mumu_manager;
pub mod mumu_probe_report;
mod mumu_process;
mod mumu_restart;
pub mod process_job;
pub mod process_liveness;
mod swipe;

pub use adb_fallback::AdbDeviceSession;
pub use atomic_fs::{read_text_file, write_file_atomic};
pub use mumu_app::{relaunch_mumu_app, validate_android_package};
pub use mumu_ipc::{CaptureSample, MuMuIpcSession, TapTiming};
pub use mumu_manager::{
    MuMuInstanceInfo, MuMuInstanceSetting, MuMuTargetSelector, candidate_ipc_dlls, find_mumu_adb,
    find_mumu_manager, list_mumu_instances, parse_hwnd_hex, parse_manager_info_json,
    parse_manager_setting_json, query_mumu_instance_setting, select_mumu_instance,
};
pub use mumu_probe_report::{DllProbeReport, SymbolStatus, load_frame_png, probe_dll, save_frame_png};
pub use mumu_process::running_mumu_root;
pub use process_job::Win32JobObjectBinder;
pub use process_liveness::{
    current_process_start_time_100ns, is_process_alive_with_start_time, process_start_time_100ns,
};
