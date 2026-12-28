//! The "save as" window of Windows for files a player exports.

use tauri::WebviewWindow;

/// Asks where to save and writes `text` there. `false` when the player closed the window.
#[tauri::command]
pub(crate) async fn save_json_file(window: WebviewWindow, name: String, text: String) -> Result<bool, String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|err| format!("save_dialog_failed: {err}"))?.0 as isize;
    #[cfg(not(windows))]
    let owner = { let _ = window; 0 };
    // The window stays open as long as the player likes, so it gets a thread that may wait.
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = ask(owner, &name)? else { return Ok(false) };
        std::fs::write(path, text).map_err(|err| format!("file_not_saved: {err}"))?;
        Ok(true)
    })
    .await
    .map_err(|err| format!("save_dialog_failed: {err}"))?
}

/// `OPENFILENAMEW` of commdlg.h.
#[cfg(windows)]
#[repr(C)]
struct OpenFileName {
    size: u32,
    owner: isize,
    instance: isize,
    filter: *const u16,
    custom_filter: *mut u16,
    custom_filter_len: u32,
    filter_index: u32,
    file: *mut u16,
    file_len: u32,
    file_title: *mut u16,
    file_title_len: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: *const std::ffi::c_void,
    template: *const u16,
    reserved: *const std::ffi::c_void,
    reserved_number: u32,
    flags_ex: u32,
}

#[cfg(windows)]
fn ask(owner: isize, name: &str) -> Result<Option<std::path::PathBuf>, String> {
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::{null, null_mut};

    const OVERWRITE_PROMPT: u32 = 0x2;
    const HIDE_READ_ONLY: u32 = 0x4;
    /// The program's own folder must not follow the player's choice.
    const KEEP_CURRENT_FOLDER: u32 = 0x8;
    const FOLDER_MUST_EXIST: u32 = 0x800;

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetSaveFileNameW(dialog: *mut OpenFileName) -> i32;
        fn CommDlgExtendedError() -> u32;
    }
    let mut file: Vec<u16> = name.encode_utf16().collect();
    file.resize(32_768.max(file.len() + 1), 0);
    let filter: Vec<u16> = "JSON 文件 (*.json)\0*.json\0\0".encode_utf16().collect();
    let extension: Vec<u16> = "json\0".encode_utf16().collect();
    let mut dialog = OpenFileName {
        size: size_of::<OpenFileName>() as u32,
        owner,
        instance: 0,
        filter: filter.as_ptr(),
        custom_filter: null_mut(),
        custom_filter_len: 0,
        filter_index: 1,
        file: file.as_mut_ptr(),
        file_len: file.len() as u32,
        file_title: null_mut(),
        file_title_len: 0,
        initial_dir: null(),
        title: null(),
        flags: OVERWRITE_PROMPT | HIDE_READ_ONLY | KEEP_CURRENT_FOLDER | FOLDER_MUST_EXIST,
        file_offset: 0,
        file_extension: 0,
        default_extension: extension.as_ptr(),
        custom_data: 0,
        hook: null(),
        template: null(),
        reserved: null(),
        reserved_number: 0,
        flags_ex: 0,
    };
    // SAFETY: every pointer is null or a NUL-terminated buffer that outlives this synchronous call, and
    // `file_len` is the size of the only buffer it writes to.
    let (chosen, error) = unsafe { (GetSaveFileNameW(&mut dialog) != 0, CommDlgExtendedError()) };
    if chosen {
        let end = file.iter().position(|&unit| unit == 0).unwrap_or(file.len());
        return Ok(Some(std::ffi::OsString::from_wide(&file[..end]).into()));
    }
    // Without a choice, 0 means that the player closed the window.
    if error == 0 { Ok(None) } else { Err(format!("save_dialog_failed: {error:#x}")) }
}

#[cfg(not(windows))]
fn ask(_owner: isize, _name: &str) -> Result<Option<std::path::PathBuf>, String> {
    Err("save_dialog_failed: not Windows".into())
}
