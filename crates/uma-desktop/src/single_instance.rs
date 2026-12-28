use std::{fs, io, path::Path};

/// Asks the program that is already open to show its window. False when it does not listen.
pub(super) use signal::send as call_owner;
/// Runs `called` each time the program is started once more, until the answer is dropped.
pub(super) use signal::{Listener, listen as on_second_start};

/// Waits a moment for a program that is just closing.
pub(super) fn acquire_soon(dir: &Path) -> io::Result<Option<fs::File>> {
    for _ in 0..30 {
        if let Some(lock) = acquire(dir)? {
            return Ok(Some(lock));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(None)
}

#[cfg(windows)]
mod signal {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    use std::{ffi::c_void, io, path::Path};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateEventW(security: *const c_void, manual_reset: i32, initial: i32, name: *const u16) -> *mut c_void;
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
        fn SetEvent(event: *mut c_void) -> i32;
        fn WaitForSingleObject(object: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(object: *mut c_void) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
    }
    const EVENT_MODIFY_STATE: u32 = 2;
    const ANY_PROCESS: u32 = u32::MAX;
    const FOREVER: u32 = u32::MAX;

    /// One name for each settings folder, like the lock.
    fn name(dir: &Path) -> Vec<u16> {
        let mut hash = DefaultHasher::new();
        dir.hash(&mut hash);
        format!("Local\\CurrenStudio-show-{:016x}", hash.finish()).encode_utf16().chain([0]).collect()
    }

    pub(crate) fn send(dir: &Path) -> bool {
        let name = name(dir);
        // SAFETY: the name is NUL-terminated and outlives the calls. The handle is used and closed here only.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if event.is_null() {
                return false;
            }
            // Only the program the player has just started may hand the foreground on.
            AllowSetForegroundWindow(ANY_PROCESS);
            let sent = SetEvent(event) != 0;
            CloseHandle(event);
            sent
        }
    }

    /// Without a window nobody should be told that it was called.
    pub(crate) struct Listener {
        ended: Arc<AtomicBool>,
        event: usize,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            self.ended.store(true, Ordering::Release);
            // SAFETY: only this listener closes the handle, below.
            unsafe { SetEvent(self.event as *mut c_void) };
            let _ = self.thread.take().map(std::thread::JoinHandle::join);
            // SAFETY: the thread has ended and nobody else has the handle.
            unsafe { CloseHandle(self.event as *mut c_void) };
        }
    }

    pub(crate) fn listen(dir: &Path, called: impl Fn() + Send + 'static) -> io::Result<Listener> {
        let name = name(dir);
        // SAFETY: the name is NUL-terminated and outlives the call.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        let (event, ended) = (event as usize, Arc::new(AtomicBool::new(false)));
        let seen = Arc::clone(&ended);
        let thread = std::thread::Builder::new().name("second-start".into()).spawn(move || {
            // SAFETY: the listener closes the handle only after this thread has ended.
            while unsafe { WaitForSingleObject(event as *mut c_void, FOREVER) } == 0 && !seen.load(Ordering::Acquire) {
                called();
            }
        })?;
        Ok(Listener { ended, event, thread: Some(thread) })
    }
}

#[cfg(not(windows))]
mod signal {
    pub(crate) fn send(_: &std::path::Path) -> bool {
        false
    }

    pub(crate) struct Listener;

    pub(crate) fn listen(_: &std::path::Path, _: impl Fn() + Send + 'static) -> std::io::Result<Listener> {
        Ok(Listener)
    }
}

/// The OS releases the lock even if the UI or the browser shell terminates abruptly.
pub(super) fn acquire(dir: &Path) -> io::Result<Option<fs::File>> {
    fs::create_dir_all(dir)?;
    let file = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(dir.join("desktop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_second_start_reaches_only_the_owner_of_its_folder() {
        let dir = std::env::temp_dir().join(format!("curren-second-start-{}", std::process::id()));
        assert!(!call_owner(&dir), "nobody listens yet");
        let (called, calls) = std::sync::mpsc::channel();
        let listener = on_second_start(&dir, move || called.send(()).unwrap()).unwrap();
        for _ in 0..2 {
            assert!(call_owner(&dir));
            calls.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        }
        assert!(!call_owner(&dir.join("other")));
        // Once the window is gone a second start has to say so itself.
        drop(listener);
        assert!(!call_owner(&dir));
    }

    #[test]
    fn second_instance_waits_until_owner_exits() {
        let dir = std::env::temp_dir().join(format!("curren-desktop-lock-{}", std::process::id()));
        let first = acquire(&dir).unwrap().unwrap();
        assert!(acquire(&dir).unwrap().is_none());
        drop(first);
        drop(acquire(&dir).unwrap().unwrap());
        fs::remove_file(dir.join("desktop.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
