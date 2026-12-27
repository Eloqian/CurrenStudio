#[cfg(windows)]
pub(crate) fn show(message: &str, error: bool) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            text: *const u16,
            title: *const u16,
            kind: u32,
        ) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "Curren Studio".encode_utf16().chain([0]).collect();
    // SAFETY: both strings are NUL-terminated and live until the synchronous dialog returns.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            if error { 0x10 } else { 0x40 },
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn show(message: &str, _: bool) {
    eprintln!("{message}");
}

#[cfg(windows)]
pub(crate) fn open_url(url: &str) -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> isize;
    }
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // SAFETY: Both strings are NUL-terminated and live until the synchronous ShellExecuteW call returns.
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!("无法打开浏览器（错误码 {rc}）"))
    }
}

#[cfg(not(windows))]
pub(crate) fn open_url(_url: &str) -> Result<(), String> {
    Err("当前系统不支持自动打开浏览器".into())
}
