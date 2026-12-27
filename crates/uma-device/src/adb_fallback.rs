//! Android Debug Bridge transport for a single explicitly selected device.
use crate::mumu_app::{adb_start, adb_stop, relaunch_target};
use crate::mumu_probe_report::decode_frame_png;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use crate::background_command::background_command;
use uma_core::{ActionIntent, DeviceError, DeviceInfo, DevicePort, Frame, ServerRegion};

mod focus;
#[cfg(test)]
mod tests;

static NEXT_FRAME_ID: AtomicU64 = AtomicU64::new(1);

type AdbCommand = dyn Fn(&[&str], Duration) -> Result<Vec<u8>, DeviceError> + Send + Sync;

enum Surface {
    /// Only the standalone launch and stop utilities may use a region default.
    Standalone,
    Preview,
    Verified {
        frame_id: u64,
        window: String,
        dimensions: (u32, u32),
    },
}

enum Input {
    Tap(i32, i32),
    Swipe(i32, i32, i32, i32, u32),
    Key(i32),
}

/// Android's swipe releases immediately and draganddrop holds at the start.
/// Send one contact in one remote shell. Only integer coordinates and timing
/// values enter the script. The exit trap releases even after a failed move.
fn controlled_drag(from: (i32, i32), to: (i32, i32), travel: u64, settle: u64) -> String {
    use std::fmt::Write;
    let (x, y) = from;
    let mut script = format!(
        "set -e; x={x}; y={y}; input -d 0 motionevent DOWN $x $y; \
         trap 'input -d 0 motionevent UP $x $y || exit 1' EXIT"
    );
    // Bound the number of Android input processes per gesture.
    let steps = (travel / 40).clamp(4, 12) as u32;
    let mut elapsed = 0;
    for step in 1..=steps {
        let deadline = travel * u64::from(step) / u64::from(steps);
        let delay = deadline - elapsed;
        let (x, y) = crate::swipe::position(from, to, step, steps, true);
        write!(
            script,
            "; sleep {}.{:03}; input -d 0 motionevent MOVE {x} {y}; x={x}; y={y}",
            delay / 1000,
            delay % 1000,
        )
        .unwrap();
        elapsed = deadline;
    }
    write!(script, "; sleep 0.{settle:03}").unwrap();
    script
}

pub struct AdbDeviceSession {
    command: Box<AdbCommand>,
    package_name: String,
    app_cloned_index: Option<i32>,
    surface: Mutex<Surface>,
    timeout: Duration,
}

impl AdbDeviceSession {
    /// An empty package selects the region default for standalone utilities only.
    /// Bind the configured clone before starting an automated session.
    pub fn new(
        adb_exe: PathBuf,
        serial: String,
        package_name: String,
    ) -> Result<Self, DeviceError> {
        if serial.trim().is_empty() || serial.contains('\0') {
            return Err(DeviceError::InvalidInput("invalid ADB serial".into()));
        }
        // adb shell forwards command arguments to the Android shell.
        if !package_name.is_empty()
            && !package_name.split('.').all(|part| {
                part.starts_with(|c: char| c.is_ascii_alphabetic())
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            return Err(DeviceError::InvalidInput(
                "invalid Android package name".into(),
            ));
        }
        let adb_exe = adb_exe
            .canonicalize()
            .map_err(|e| DeviceError::InvalidInput(format!("ADB executable path: {e}")))?;
        if !adb_exe.is_file() {
            return Err(DeviceError::InvalidInput(
                "expected an ADB executable file".into(),
            ));
        }
        #[cfg(windows)]
        if !adb_exe
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(DeviceError::InvalidInput(
                "expected a native ADB .exe".into(),
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if adb_exe
                .metadata()
                .map_err(|e| DeviceError::Io(e.to_string()))?
                .permissions()
                .mode()
                & 0o111
                == 0
            {
                return Err(DeviceError::InvalidInput(
                    "ADB file is not executable".into(),
                ));
            }
        }
        Ok(Self {
            command: Box::new(move |args, timeout| {
                Self::run_command(&adb_exe, &serial, args, timeout)
            }),
            surface: Mutex::new(Surface::Standalone),
            package_name,
            app_cloned_index: None,
            timeout: Duration::from_secs(10),
        })
    }

    pub fn with_app_cloned_index(mut self, index: i32) -> Self {
        self.app_cloned_index = Some(index);
        self.surface = Mutex::new(Surface::Preview);
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout.max(Duration::from_millis(50));
        self
    }

    fn run(&self, args: &[&str]) -> Result<Vec<u8>, DeviceError> {
        (self.command)(args, self.timeout)
    }

    fn run_command(
        adb_exe: &Path,
        serial: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Vec<u8>, DeviceError> {
        let mut child = background_command(adb_exe)
            .args(["-s", serial])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| DeviceError::Io(format!("start ADB: {e}")))?;
        let mut out_pipe = child.stdout.take().expect("piped stdout");
        let mut err_pipe = child.stderr.take().expect("piped stderr");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out_pipe.read_to_end(&mut buf);
            buf
        });
        let err_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.read_to_end(&mut buf);
            buf
        });
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_thread.join();
                    let _ = err_thread.join();
                    return Err(DeviceError::Io("ADB command timed out".into()));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = out_thread.join();
                    let _ = err_thread.join();
                    return Err(DeviceError::Io(format!("wait ADB: {e}")));
                }
            }
        };
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = err_thread.join().unwrap_or_default();
        if !status.success() {
            return Err(DeviceError::Io(format!(
                "ADB {}: {}",
                status,
                String::from_utf8_lossy(&stderr).trim()
            )));
        }
        Ok(stdout)
    }

    fn surface(&self) -> Result<MutexGuard<'_, Surface>, DeviceError> {
        self.surface
            .lock()
            .map_err(|_| DeviceError::Io("ADB session poisoned".into()))
    }

    fn focused_window(&self) -> Option<focus::Window> {
        if self.package_name.is_empty() || self.app_cloned_index != Some(0) {
            return None;
        }
        let dump = self.run(&["shell", "dumpsys", "window"]).ok()?;
        focus::owner(std::str::from_utf8(&dump).ok()?, &self.package_name)
    }

    fn current_surface(&self, token: &str) -> Option<(u32, u32)> {
        let focused = self.focused_window().filter(|w| w.token == token)?;
        if let Some(size) = focused.dimensions {
            return Some(size);
        }
        // Some Android builds omit cur=. Read only the PNG header and
        // bracket the capture with the same foreground-window check.
        let bytes = self.run(&["exec-out", "screencap", "-p"]).ok()?;
        let reader = png::Decoder::new(&bytes[..]).read_info().ok()?;
        let size = reader.info().size();
        (self.focused_window()? == focused).then_some(size)
    }

    fn take_focus(&self, surface: &mut Surface, frame_id: Option<u64>) -> Result<(), DeviceError> {
        let Surface::Verified {
            frame_id: current,
            window,
            dimensions,
        } = surface
        else {
            return Err(DeviceError::PreContactRejected("unowned ADB frame".into()));
        };
        if frame_id.is_some_and(|id| id != *current) {
            return Err(DeviceError::PreContactRejected("stale ADB frame".into()));
        }
        let focused = self.current_surface(window) == Some(*dimensions);
        *surface = Surface::Preview;
        if !focused {
            return Err(DeviceError::PreContactRejected(
                "ADB focus or dimensions changed".into(),
            ));
        }
        Ok(())
    }

    fn input(
        &self,
        frame_id: Option<u64>,
        cancelled: &AtomicBool,
        gesture: Input,
    ) -> Result<(), DeviceError> {
        let mut surface = self.surface()?;
        self.take_focus(&mut surface, frame_id)?;
        // The probe can block. Recheck cancellation immediately before contact.
        if cancelled.load(Ordering::Acquire) {
            return Err(DeviceError::PreContactRejected("input cancelled".into()));
        }
        let send = |command: &str, values: &[String]| {
            let mut args = vec!["shell", "input", "-d", "0", command];
            args.extend(values.iter().map(String::as_str));
            self.run(&args).map(drop)
        };
        match gesture {
            Input::Tap(x, y) => send("tap", &[x.to_string(), y.to_string()]),
            Input::Swipe(x1, y1, x2, y2, ms) => {
                let settle = crate::swipe::settle_ms(ms.into());
                if (x1, y1) != (x2, y2) && settle > 0 {
                    let script =
                        controlled_drag((x1, y1), (x2, y2), u64::from(ms), settle);
                    self.run(&["shell", &script]).map(drop)
                } else {
                    send(
                        "swipe",
                        &[
                            x1.to_string(),
                            y1.to_string(),
                            x2.to_string(),
                            y2.to_string(),
                            ms.to_string(),
                        ],
                    )
                }
            }
            Input::Key(key) => send("keyevent", &[key.to_string()]),
        }
    }

    fn connected_target(
        &self,
        surface: &mut Surface,
        requested: &str,
    ) -> Result<&str, DeviceError> {
        let pkg = relaunch_target(&self.package_name, self.app_cloned_index, requested)?;
        *surface = Surface::Preview;
        Ok(pkg)
    }

    fn standalone_package(&self, region: ServerRegion) -> &str {
        if self.package_name.is_empty() {
            region.default_package()
        } else {
            &self.package_name
        }
    }

    pub fn launch_game(&self, region: ServerRegion) -> Result<(), DeviceError> {
        let mut surface = self.surface()?;
        if !matches!(*surface, Surface::Standalone) {
            let pkg = self.connected_target(&mut surface, "")?;
            return self.run(&adb_start(pkg)).map(drop);
        }
        self.run(&[
            "shell",
            "monkey",
            "-p",
            self.standalone_package(region),
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ])
        .map(drop)
    }

    pub fn force_stop_game(&self, region: ServerRegion) -> Result<(), DeviceError> {
        let mut surface = self.surface()?;
        if !matches!(*surface, Surface::Standalone) {
            let pkg = self.connected_target(&mut surface, "")?;
            return self.run(&adb_stop(pkg)).map(drop);
        }
        self.run(&["shell", "am", "force-stop", self.standalone_package(region)])
            .map(drop)
    }
}

impl DevicePort for AdbDeviceSession {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "adb_fallback".into(),
            instance_index: -1, // ADB addresses devices by serial.
            display_id: 0,      // screencap and input both target the default display.
            dll_path: None,
            dll_sha256: None,
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        self.capture_frame_with_trust().map(|(frame, _)| frame)
    }

    fn capture_frame_with_trust(&self) -> Result<(Frame, bool), DeviceError> {
        let mut surface = self.surface()?;
        *surface = Surface::Preview;
        let before = self.focused_window();
        let png = self.run(&["exec-out", "screencap", "-p"])?;
        let mut frame = decode_frame_png(&png[..])?;
        frame.captured_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| DeviceError::Io(e.to_string()))?
            .as_millis() as u64;
        frame.frame_id = NEXT_FRAME_ID.fetch_add(1, Ordering::Relaxed);
        let dimensions = (frame.width, frame.height);
        if let Some(window) = before
            && window.dimensions.is_none_or(|size| size == dimensions)
            && self.focused_window().as_ref() == Some(&window)
        {
            *surface = Surface::Verified {
                frame_id: frame.frame_id,
                window: window.token,
                dimensions,
            };
            Ok((frame, true))
        } else {
            Ok((frame, false))
        }
    }

    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.input(None, &AtomicBool::new(false), Input::Tap(x, y))
    }

    fn swipe_device_px(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration_ms: u32,
    ) -> Result<(), DeviceError> {
        self.input(
            None,
            &AtomicBool::new(false),
            Input::Swipe(x1, y1, x2, y2, duration_ms),
        )
    }

    fn dispatch_frame_input(
        &self,
        frame_id: u64,
        intent: &ActionIntent,
        cancelled: &AtomicBool,
    ) -> Result<(), DeviceError> {
        let gesture = match *intent {
            ActionIntent::Tap { x, y, .. } | ActionIntent::ConsumableTap { x, y, .. } => {
                Input::Tap(x, y)
            }
            ActionIntent::LongPress {
                x, y, duration_ms, ..
            } => Input::Swipe(x, y, x, y, duration_ms),
            ActionIntent::Swipe {
                x1,
                y1,
                x2,
                y2,
                duration_ms,
                ..
            } => Input::Swipe(x1, y1, x2, y2, duration_ms),
            ActionIntent::Wait { .. } | ActionIntent::Stop { .. } => return Ok(()),
        };
        self.input(Some(frame_id), cancelled, gesture)
    }

    fn press_key(&self, android_keycode: i32) -> Result<(), DeviceError> {
        self.input(None, &AtomicBool::new(false), Input::Key(android_keycode))
    }

    fn verified_close_target(&self) -> Option<(i32, String, i32)> {
        let surface = self.surface().ok()?;
        if !matches!(*surface, Surface::Verified { .. }) {
            return None;
        }
        let pkg = relaunch_target(&self.package_name, self.app_cloned_index, "").ok()?;
        Some((self.device_info().instance_index, pkg.into(), self.app_cloned_index?))
    }

    fn close_connected_app(&self) -> Result<(), DeviceError> {
        let mut surface = self.surface()?;
        self.take_focus(&mut surface, None)?;
        let pkg = relaunch_target(&self.package_name, self.app_cloned_index, "")?;
        self.run(&adb_stop(pkg)).map(drop)
    }

    fn relaunch_app(&self, package: &str) -> Result<(), DeviceError> {
        let mut surface = self.surface()?;
        let pkg = self.connected_target(&mut surface, package)?;
        self.run(&adb_stop(pkg))?;
        self.run(&adb_start(pkg)).map(drop)
    }
}
