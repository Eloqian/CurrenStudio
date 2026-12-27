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
