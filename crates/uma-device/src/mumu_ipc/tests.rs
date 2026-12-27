use super::*;

#[test]
fn android_to_linux_keycode_maps_and_rejects_unknown() {
    assert_eq!(android_to_linux_keycode(4).unwrap(), 158);
    assert_eq!(android_to_linux_keycode(3).unwrap(), 172);
    assert_eq!(android_to_linux_keycode(66).unwrap(), 28);
    assert!(android_to_linux_keycode(-1).is_err());
    assert!(android_to_linux_keycode(9999).is_err());
}

#[test]
fn missing_either_touch_export_is_a_pre_contact_rejection() {
    extern "C" fn down(_: i32, _: i32, _: i32, _: i32, _: i32) -> i32 {
        unreachable!()
    }
    extern "C" fn up(_: i32, _: i32, _: i32) -> i32 {
        unreachable!()
    }
    for pair in [
        touch_exports(None, Some(up)),
        touch_exports(Some(down), None),
    ] {
        assert!(matches!(pair, Err(DeviceError::PreContactRejected(_))));
    }
    assert!(touch_exports(Some(down), Some(up)).is_ok());
}

#[test]
fn flip_preserves_pixels_and_reverses_whole_scanlines() {
    let raw: Vec<u8> = (0..24).collect();
    let frame = flip_scanlines(&raw, 8);
    assert_eq!(Arc::strong_count(&frame), 1);
    assert_eq!(&*frame, [&raw[16..], &raw[8..16], &raw[..8]].concat());
    assert_eq!(&*flip_scanlines(&raw, 24), raw);
}

/// The emulator's library, reduced to a list of calls. Every connection gets the next handle.
mod restart {
    use super::super::*;
    use crate::mumu_restart::Manager;
    use std::cell::Cell;

    static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static NEXT: AtomicI32 = AtomicI32::new(7);

    fn note(call: String) -> i32 {
        CALLS.lock().unwrap().push(call);
        0
    }
    fn calls() -> Vec<String> { std::mem::take(&mut *CALLS.lock().unwrap()) }

    extern "C" fn connect(_: *const u16, index: i32) -> i32 {
        note(format!("connect {index}"));
        NEXT.fetch_add(1, Ordering::Relaxed)
    }
    extern "C" fn disconnect(handle: i32) { note(format!("disconnect {handle}")); }
    extern "C" fn display_id(handle: i32, _: *const c_char, _: i32) -> i32 {
        if handle == 0 { note("closed handle used".into()); }
        3
    }
    extern "C" fn capture(handle: i32, _: i32, _: i32, w: *mut i32, h: *mut i32, _: *mut u8) -> i32 {
        if handle == 0 { note("closed handle used".into()); }
        // SAFETY: The session passes two valid integers. The zeroed pixels stay as they are.
        unsafe { (*w, *h) = (4, 2) };
        0
    }
    extern "C" fn down(handle: i32, _: i32, _: i32, _: i32, _: i32) -> i32 { note(format!("down {handle}")) }
    extern "C" fn up(handle: i32, _: i32, _: i32) -> i32 { note(format!("up {handle}")) }

    fn session() -> MuMuIpcSession {
        let api = NemuApi {
            connect, disconnect, get_display_id: display_id, capture_display: capture,
            touch_down: Some(down), touch_up: Some(up), key_down: None, key_up: None, input_text: None,
        };
        let handle = relaunch::open_handle(&api, Path::new("root"), 2).unwrap();
        MuMuIpcSession {
            // SAFETY: Already loaded in every process. Nothing is called through it here.
            _lib: unsafe { Library::new("kernel32.dll") }.unwrap(),
            api, dll_path: "none".into(), dll_sha256: String::new(), instance_index: 2,
            app_package: "org.example.game".into(), app_cloned_index: 0, mumu_root: "root".into(),
            handle: AtomicI32::new(handle), held_display: Mutex::new(None),
            state: Mutex::new(SessionState { raw_bottom_up: Vec::new(), captured: None }),
        }
    }

    /// Switches at once, and tries to use the session while the emulator is off.
    struct Vm<'a> { session: &'a MuMuIpcSession, on: Cell<bool>, old_frame: u64, starts: bool }

    impl Manager for Vm<'_> {
        fn info(&self, index: &str) -> Result<Vec<u8>, DeviceError> {
            let on = self.on.get();
            Ok(format!(r#"{{"index":"{index}","is_process_started":{on},"is_android_started":{on}}}"#).into_bytes())
        }
        fn power(&self, index: &str, action: &str) -> Result<(), DeviceError> {
            note(format!("{action} {index}"));
            assert!(self.session.touch_down_frame_px(self.old_frame, 1, 1).unwrap_err().is_definitive_pre_contact());
            assert!(self.session.tap_device_px(1, 1).unwrap_err().is_definitive_pre_contact());
            assert!(matches!(self.session.capture_frame(), Err(DeviceError::NotConnected)));
            self.on.set(action == "launch");
            if action == "launch" && !self.starts { Err(DeviceError::Io("refused".into())) } else { Ok(()) }
        }
    }

    #[test]
    #[cfg(windows)]
    fn nothing_uses_the_old_connection_once_the_emulator_goes_down() {
        let session = session();
        let old_frame = session.capture_frame().unwrap().frame_id;
        session.touch_down_frame_px(old_frame, 1, 1).unwrap();
        let old_frame = session.capture_frame().unwrap().frame_id;
        session.restart_with(&Vm { session: &session, on: Cell::new(true), old_frame, starts: true }, &|| true).unwrap();
        // The finger that was down is lifted on the old connection, which then ends for good.
        assert_eq!(calls(), ["connect 2", "down 7", "up 7", "disconnect 7", "shutdown 2", "launch 2", "connect 2"]);
        assert!(session.touch_down_frame_px(old_frame, 1, 1).unwrap_err().is_definitive_pre_contact());
        session.capture_frame().unwrap();
        session.tap_device_px(1, 1).unwrap();
        assert_eq!(calls(), ["down 8", "up 8"]);

        // Closed by a restart that failed, so there is nothing left to end with the session.
        let old_frame = session.capture_frame().unwrap().frame_id;
        session.restart_with(&Vm { session: &session, on: Cell::new(true), old_frame, starts: false }, &|| true).unwrap_err();
        drop(session);
        assert_eq!(calls(), ["disconnect 8", "shutdown 2", "launch 2"]);
    }
}
