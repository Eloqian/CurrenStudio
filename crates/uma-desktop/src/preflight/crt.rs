//! Microsoft's Visual C++ runtime. ONNX Runtime does not check it: with one that is too old it ends the whole
//! program while it loads. So it is only loaded after this check.

const FILES: [&str; 4] = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll"];
/// ONNX Runtime 1.23.2 is built with this version (tools/installer/requirements.nsh).
const OLDEST: (u16, u16) = (14, 40);

/// Every file is there and new enough for text recognition and the AI.
pub(super) fn usable() -> bool {
    FILES.into_iter().all(|name| version(name).is_some_and(|version| version >= OLDEST))
}

#[cfg(not(windows))]
fn version(_: &str) -> Option<(u16, u16)> {
    Some(OLDEST)
}

/// The version of the file that Windows takes for this name.
#[cfg(windows)]
fn version(name: &str) -> Option<(u16, u16)> {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }
    #[link(name = "version")]
    unsafe extern "system" {
        fn GetFileVersionInfoSizeW(name: *const u16, unused: *mut u32) -> u32;
        fn GetFileVersionInfoW(name: *const u16, unused: u32, size: u32, data: *mut c_void) -> i32;
        fn VerQueryValueW(data: *const c_void, block: *const u16, value: *mut *mut c_void, size: *mut u32) -> i32;
    }
    const APPLICATION_DIR_AND_SYSTEM32: u32 = 0x200 | 0x800;
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut path = vec![0u16; 1024];
    // SAFETY: the name is NUL-terminated, the buffer is as long as stated, and the library is released once.
    let length = unsafe {
        let module = LoadLibraryExW(wide.as_ptr(), null_mut(), APPLICATION_DIR_AND_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let length = GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32);
        FreeLibrary(module);
        length as usize
    };
    if length == 0 || length >= path.len() {
        return None;
    }
    // SAFETY: the path is NUL-terminated, the data is as long as Windows asked for, and the value found
    // inside it is copied while the data lives.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        let mut data = vec![0u8; size as usize];
        let (mut value, mut value_size) = (null_mut(), 0);
        let root = [u16::from(b'\\'), 0];
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0
            || VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &raw mut value, &raw mut value_size) == 0
            || value_size < 12
        {
            return None;
        }
        // VS_FIXEDFILEINFO: signature, structure version, then major and minor of the file version.
        let version = value.cast::<u32>().add(2).read_unaligned();
        Some(((version >> 16) as u16, version as u16))
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_version_comes_from_the_file_and_a_missing_file_has_none() {
        assert!(super::version("kernel32.dll").is_some());
        assert_eq!(super::version("no-such-runtime.dll"), None);
    }
}
