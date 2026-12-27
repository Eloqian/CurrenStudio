//! Isolated FFI boundary for MuMuPlayer 12 external_renderer_ipc.dll.
//!
//! Names, parameters and call order follow MuMuPlayerExtras.cpp of MaaFramework (LGPL-3.0, licenses/LGPL-3.0.txt).

use std::ffi::{CString, c_char};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use libloading::Library;
use tracing::info;
use uma_core::{ActionIntent, DeviceError, DeviceInfo, DevicePort, Frame, PixelFormat};

mod contact;
mod relaunch;

use crate::mumu_display_id::{CapturedDisplay, resolve_capture_display, resolve_input_display};
use crate::mumu_probe_report::sha256_bytes;
use contact::Gesture;

type FnNemuConnect = unsafe extern "C" fn(*const u16, i32) -> i32;
type FnNemuDisconnect = unsafe extern "C" fn(i32);
type FnNemuGetDisplayId = unsafe extern "C" fn(i32, *const c_char, i32) -> i32;
type FnNemuCaptureDisplay = unsafe extern "C" fn(i32, i32, i32, *mut i32, *mut i32, *mut u8) -> i32;
type FnNemuTouchDown = unsafe extern "C" fn(i32, i32, i32, i32, i32) -> i32;
type FnNemuTouchUp = unsafe extern "C" fn(i32, i32, i32) -> i32;
type FnNemuKeyDown = unsafe extern "C" fn(i32, i32, i32) -> i32;
type FnNemuKeyUp = unsafe extern "C" fn(i32, i32, i32) -> i32;
type FnNemuInputText = unsafe extern "C" fn(i32, i32, *const c_char) -> i32;

#[derive(Debug, Clone)]
pub struct CaptureSample {
    pub frame: Frame,
    pub display_id: i32,
    pub verified_package_surface: bool,
    pub sdk_ms: f64,
    pub flip_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct TapTiming {
    pub display_id: i32,
    pub down_ms: f64,
    pub up_ms: f64,
    pub total_ms: f64,
}

struct NemuApi {
    connect: FnNemuConnect,
    disconnect: FnNemuDisconnect,
    get_display_id: FnNemuGetDisplayId,
    capture_display: FnNemuCaptureDisplay,
    touch_down: Option<FnNemuTouchDown>,
    touch_up: Option<FnNemuTouchUp>,
    key_down: Option<FnNemuKeyDown>,
    key_up: Option<FnNemuKeyUp>,
    input_text: Option<FnNemuInputText>,
}

struct SessionState {
    raw_bottom_up: Vec<u8>,
    captured: Option<CapturedDisplay>,
}

pub struct MuMuIpcSession {
    _lib: Library,
    api: NemuApi,
    dll_path: PathBuf,
    dll_sha256: String,
    instance_index: i32,
    app_package: String,
    app_cloned_index: i32,
    mumu_root: PathBuf,
    /// 0 while the emulator restarts. Read it under one of the two locks below.
    handle: AtomicI32,
    state: Mutex<SessionState>,
    // UP must remain available while a capture owns the pixel buffer.
    held_display: Mutex<Option<i32>>,
}

unsafe fn load_symbol<T: Copy>(lib: &Library, name: &str) -> Result<T, DeviceError> {
    // SAFETY: Caller specifies exact C ABI function pointer signature matching external_renderer_ipc.dll.
    let sym = unsafe { lib.get::<T>(name.as_bytes()) }
        .map_err(|e| DeviceError::Io(format!("missing symbol '{name}': {e}")))?;
    Ok(*sym)
}

unsafe fn load_opt_symbol<T: Copy>(lib: &Library, name: &str) -> Option<T> {
    // SAFETY: Optional input export lookup using exact C ABI function pointer signature.
    unsafe { lib.get::<T>(name.as_bytes()) }.ok().map(|s| *s)
}

fn require_fn<T: Copy>(opt: Option<T>, name: &'static str) -> Result<T, DeviceError> {
    opt.ok_or_else(|| DeviceError::Io(format!("symbol '{name}' unavailable in loaded DLL")))
}

fn touch_exports(
    down: Option<FnNemuTouchDown>,
    up: Option<FnNemuTouchUp>,
) -> Result<(FnNemuTouchDown, FnNemuTouchUp), DeviceError> {
    down.zip(up).ok_or_else(|| {
        DeviceError::PreContactRejected("touch down/up exports unavailable in loaded DLL".into())
    })
}

fn check_sdk(op: &'static str, code: i32) -> Result<(), DeviceError> {
    if code == 0 {
        Ok(())
    } else {
        Err(DeviceError::SdkError { op, code })
    }
}

/// Maps Android `KeyEvent` keycodes expected by `DevicePort::press_key` onto Linux input-event codes.
pub fn android_to_linux_keycode(android_keycode: i32) -> Result<i32, DeviceError> {
    match android_keycode {
        4 => Ok(158),   // KEYCODE_BACK -> KEY_BACK
        3 => Ok(172),   // KEYCODE_HOME -> KEY_HOMEPAGE
        66 => Ok(28),   // KEYCODE_ENTER -> KEY_ENTER
        111 => Ok(1),   // KEYCODE_ESCAPE -> KEY_ESC
        187 => Ok(580), // KEYCODE_APP_SWITCH -> KEY_APPSELECT
        _ => Err(DeviceError::InvalidInput(format!(
            "unsupported Android keycode: {android_keycode}"
        ))),
    }
}

/// Copy the SDK scanlines directly into the frame's final shared allocation.
fn flip_scanlines(raw: &[u8], row_bytes: usize) -> Arc<[u8]> {
    let mut frame = Arc::<[u8]>::new_uninit_slice(raw.len());
    let dst = Arc::get_mut(&mut frame).expect("fresh allocation");
    for (row, src) in dst.chunks_mut(row_bytes).zip(raw.rchunks(row_bytes)) {
        row.write_copy_of_slice(src);
    }
    // SAFETY: Both slices have the same length and chunk count. Every
    // destination chunk was fully initialized by write_copy_of_slice.
    unsafe { frame.assume_init() }
}

impl MuMuIpcSession {
    pub fn connect(
        dll_path: &Path,
        mumu_root: &Path,
        instance_index: i32,
        app_package: &str,
        app_cloned_index: i32,
    ) -> Result<Self, DeviceError> {
        let bytes = fs::read(dll_path)
            .map_err(|e| DeviceError::Io(format!("failed to read {}: {e}", dll_path.display())))?;
        let dll_sha256 = sha256_bytes(&bytes);

        // SAFETY: Loading selected MuMu external_renderer_ipc.dll verified on disk.
        let lib = unsafe { Library::new(dll_path) }
            .map_err(|e| DeviceError::Io(format!("failed to load {}: {e}", dll_path.display())))?;

        // SAFETY: Signatures match MuMuPlayerExtras.cpp / external_renderer_ipc.h.
        let api = unsafe {
            NemuApi {
                connect: load_symbol(&lib, "nemu_connect")?,
                disconnect: load_symbol(&lib, "nemu_disconnect")?,
                get_display_id: load_symbol(&lib, "nemu_get_display_id")?,
                capture_display: load_symbol(&lib, "nemu_capture_display")?,
                touch_down: load_opt_symbol(&lib, "nemu_input_event_finger_touch_down"),
                touch_up: load_opt_symbol(&lib, "nemu_input_event_finger_touch_up"),
                key_down: load_opt_symbol(&lib, "nemu_input_event_key_down"),
                key_up: load_opt_symbol(&lib, "nemu_input_event_key_up"),
                input_text: load_opt_symbol(&lib, "nemu_input_text"),
            }
        };

        let handle = relaunch::open_handle(&api, mumu_root, instance_index)?;

        info!(
            instance_index,
            dll = %dll_path.display(),
            sha256 = %dll_sha256,
            "connected MuMu IPC session"
        );

        Ok(Self {
            _lib: lib,
            api,
            dll_path: dll_path.to_path_buf(),
            dll_sha256,
            instance_index,
            app_package: app_package.to_string(),
            app_cloned_index,
            mumu_root: mumu_root.to_path_buf(),
            handle: AtomicI32::new(handle),
            held_display: Mutex::new(None),
            state: Mutex::new(SessionState {
                raw_bottom_up: Vec::new(),
                captured: None,
            }),
        })
    }

    fn handle(&self) -> i32 {
        self.handle.load(Ordering::Acquire)
    }

    fn query_pkg_display_id(&self) -> i32 {
        let (pkg, cloned) = if self.app_package.is_empty() {
            ("default", 0)
        } else {
            (self.app_package.as_str(), self.app_cloned_index)
        };
        let Ok(c_pkg) = CString::new(pkg) else {
            return -1;
        };
        // SAFETY: Valid connected handle and null-terminated ASCII/UTF-8 package string.
        unsafe { (self.api.get_display_id)(self.handle(), c_pkg.as_ptr(), cloned) }
    }

    fn query_display_dims(&self, display_id: i32) -> Result<(i32, i32), DeviceError> {
        let mut w: i32 = 0;
        let mut h: i32 = 0;
        // SAFETY: Query mode with buffer_size=0 and nullptr pixels per MuMuPlayerExtras.cpp:498.
        let q_ret = unsafe {
            (self.api.capture_display)(self.handle(), display_id, 0, &mut w, &mut h, null_mut())
        };
        check_sdk("nemu_capture_display(query)", q_ret)?;
        Ok((w, h))
    }

    pub fn capture_rgba_top_down(&self) -> Result<CaptureSample, DeviceError> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| DeviceError::Io("session mutex poisoned".into()))?;
        // Invalidating first also revokes the previous frame if probing or reading fails.
        guard.captured = None;
        if self.handle() == 0 {
            return Err(DeviceError::NotConnected);
        }
        static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
        let frame_id = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        let surface = resolve_capture_display(
            &self.app_package,
            self.query_pkg_display_id(),
            frame_id,
            |id| self.query_display_dims(id),
        )?;
        let display_id = surface.display_id;
        let (w, h) = surface.dimensions;
        let t0 = Instant::now();

        // Both dimensions were bounded to 4096 by resolve_capture_display.
        let byte_len = w * h * 4;
        guard.raw_bottom_up.resize(byte_len as usize, 0);

        let mut w2 = w;
        let mut h2 = h;
        // SAFETY: raw_bottom_up has length `byte_len` and a valid writable pointer.
        let cap_ret = unsafe {
            (self.api.capture_display)(
                self.handle(),
                display_id,
                byte_len,
                &mut w2,
                &mut h2,
                guard.raw_bottom_up.as_mut_ptr(),
            )
        };
        let sdk_ms = t0.elapsed().as_secs_f64() * 1000.0;

        check_sdk("nemu_capture_display(read)", cap_ret)?;
        if w2 != w || h2 != h {
            return Err(DeviceError::InvalidInput(format!(
                "display resized mid-capture: {w}x{h} -> {w2}x{h2}"
            )));
        }

        let t_flip = Instant::now();
        let top_down = flip_scanlines(&guard.raw_bottom_up, w as usize * 4);
        let flip_ms = t_flip.elapsed().as_secs_f64() * 1000.0;
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let captured_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| DeviceError::Io(e.to_string()))?
            .as_millis() as u64;
        guard.captured = Some(surface);

        Ok(CaptureSample {
            frame: Frame {
                frame_id,
                width: w as u32,
                height: h as u32,
                format: PixelFormat::Rgba8,
                captured_at_ms,
                bytes: top_down,
            },
            display_id,
            verified_package_surface: surface.verified_package_surface,
            sdk_ms,
            flip_ms,
            total_ms,
        })
    }

    pub fn query_display_id_for(&self, pkg: &str, cloned: i32) -> i32 {
        let Ok(_guard) = self.state.lock() else {
            return -1;
        };
        let Ok(c_pkg) = CString::new(pkg) else {
            return -1;
        };
        // SAFETY: Valid connected handle and null-terminated package name string.
        unsafe { (self.api.get_display_id)(self.handle(), c_pkg.as_ptr(), cloned) }
    }

    fn input_display(
        &self,
        state: &mut SessionState,
        frame_id: Option<u64>,
    ) -> Result<i32, DeviceError> {
        if self.held_display.lock().expect("contact lock poisoned").is_some() {
            return Err(DeviceError::PreContactRejected("contact already active".into()));
        }
        resolve_input_display(
            &mut state.captured,
            frame_id,
            || self.query_pkg_display_id(),
            |id| self.query_display_dims(id),
        )
    }

    fn with_input_display<T>(
        &self,
        frame_id: Option<u64>,
        send: impl FnOnce(i32) -> Result<T, DeviceError>,
    ) -> Result<T, DeviceError> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| DeviceError::Io("session mutex poisoned".into()))?;
        let id = self.input_display(&mut guard, frame_id)?;
        let result = send(id);
        if matches!(result, Err(DeviceError::SdkError { .. })) {
            guard.captured = None;
        }
        result
    }

    pub fn input_text_ascii(&self, text: &str) -> Result<(), DeviceError> {
        let input_text = require_fn(self.api.input_text, "nemu_input_text")?;
        let c_text = CString::new(text)
            .map_err(|e| DeviceError::InvalidInput(format!("interior NUL in text: {e}")))?;
        self.with_input_display(None, |_| {
            // SAFETY: Valid handle, valid byte length, null-terminated C string.
            check_sdk("nemu_input_text", unsafe {
                input_text(self.handle(), text.len() as i32, c_text.as_ptr())
            })
        })
    }
}

impl DevicePort for MuMuIpcSession {
    fn device_info(&self) -> DeviceInfo {
        let display_id = self
            .state
            .lock()
            .ok()
            .and_then(|g| g.captured.map(|d| d.display_id))
            .unwrap_or(0);
        DeviceInfo {
            backend: "mumu_ipc".to_string(),
            instance_index: self.instance_index,
            display_id,
            dll_path: Some(self.dll_path.display().to_string()),
            dll_sha256: Some(self.dll_sha256.clone()),
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        self.capture_rgba_top_down().map(|s| s.frame)
    }

    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        self.capture_rgba_top_down()
            .map(|s| (s.frame, s.verified_package_surface))
    }

    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.tap_device_px_timed(x, y, 20).map(|_| ())
    }

    fn touch_down_frame_px(&self, frame_id: u64, x: i32, y: i32) -> Result<(), DeviceError> {
        let (down, _) = touch_exports(self.api.touch_down, self.api.touch_up)?;
        let mut state = self.state.lock().expect("session mutex poisoned");
        let display = self.input_display(&mut state, Some(frame_id))?;
        let (w, h) = state.captured.take().expect("verified capture").dimensions;
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return Err(DeviceError::PreContactRejected("touch outside display".into()));
        }
        let mut held = self.held_display.lock().expect("contact lock poisoned");
        *held = Some(display);
        // SAFETY: Contact 1 is reserved on the verified display until UP.
        check_sdk("nemu_input_event_finger_touch_down", unsafe { down(self.handle(), display, 1, x, y) })
    }

    fn touch_up_device_px(&self) -> Result<(), DeviceError> {
        let mut held = self.held_display.lock().expect("contact lock poisoned");
        let Some(display) = held.take() else { return Ok(()) };
        let up = require_fn(self.api.touch_up, "nemu_input_event_finger_touch_up")?;
        // SAFETY: Same live handle, display and contact as DOWN, independent of later captures.
        check_sdk("nemu_input_event_finger_touch_up", unsafe { up(self.handle(), display, 1) })
    }

    fn swipe_device_px(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration_ms: u32,
    ) -> Result<(), DeviceError> {
        let swipe = Gesture::swipe((x1, y1), (x2, y2), duration_ms);
        self.touch(None, swipe, &AtomicBool::new(false)).map(|_| ())
    }

    fn dispatch_frame_input(
        &self,
        frame_id: u64,
        intent: &ActionIntent,
        cancelled: &AtomicBool,
    ) -> Result<(), DeviceError> {
        let gesture = match *intent {
            ActionIntent::Tap { x, y, .. } | ActionIntent::ConsumableTap { x, y, .. } => {
                Gesture::hold(x, y, 20)
            }
            ActionIntent::LongPress {
                x, y, duration_ms, ..
            } => Gesture::hold(x, y, duration_ms.into()),
            ActionIntent::Swipe { x1, y1, x2, y2, duration_ms, .. } => {
                Gesture::swipe((x1, y1), (x2, y2), duration_ms)
            }
            ActionIntent::Wait { .. } | ActionIntent::Stop { .. } => return Ok(()),
        };
        self.touch(Some(frame_id), gesture, cancelled).map(|_| ())
    }

    fn press_key(&self, android_keycode: i32) -> Result<(), DeviceError> {
        let linux_keycode = android_to_linux_keycode(android_keycode)?;
        let key_down = require_fn(self.api.key_down, "nemu_input_event_key_down")?;
        let key_up = require_fn(self.api.key_up, "nemu_input_event_key_up")?;
        self.with_input_display(None, |display| {
            // SAFETY: Valid handle, display ID, mapped Linux input-event keycode.
            check_sdk("nemu_input_event_key_down", unsafe {
                key_down(self.handle(), display, linux_keycode)
            })?;
            std::thread::sleep(std::time::Duration::from_millis(15));
            // SAFETY: Release matching keycode.
            check_sdk("nemu_input_event_key_up", unsafe {
                key_up(self.handle(), display, linux_keycode)
            })
        })
    }

    fn verified_close_target(&self) -> Option<(i32, String, i32)> {
        self.close_target()
    }

    fn close_connected_app(&self) -> Result<(), DeviceError> {
        self.close_connected()
    }

    fn relaunch_app(&self, package: &str) -> Result<(), DeviceError> {
        self.relaunch_connected(package)
    }

    fn restarts_emulator(&self) -> bool {
        self.can_restart()
    }

    fn restart_emulator(&self, wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
        self.restart_connected(wanted)
    }
}

impl Drop for MuMuIpcSession {
    fn drop(&mut self) {
        self.close_handle();
    }
}

#[cfg(test)]
mod tests;
