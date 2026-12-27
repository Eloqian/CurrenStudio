//! Emulator-aware Android application relaunch helpers for MuMuPlayer 12 and ADB.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::background_command::background_command;
use uma_core::DeviceError;

use crate::mumu_manager::{find_mumu_adb, find_mumu_manager, parse_manager_info_json};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const POWER_TIMEOUT: Duration = Duration::from_secs(60);

/// Validates an Android application ID before passing it to child process arguments.
pub fn validate_android_package(package: &str) -> Result<&str, DeviceError> {
    let trimmed = package.trim();
    let valid_chars = !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'));
    if !valid_chars
        || !trimmed.contains('.')
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains("..")
    {
        return Err(DeviceError::InvalidInput(format!(
            "invalid android package name: {package:?}"
        )));
    }
    Ok(trimmed)
}

/// Only the display query accepts a clone index. Neither relaunch backend
/// can address a non-primary clone, even when the package name matches.
pub(crate) fn relaunch_target<'a>(
    connected: &'a str,
    clone: Option<i32>,
    requested: &str,
) -> Result<&'a str, DeviceError> {
    let package = validate_android_package(connected)?;
    if !requested.is_empty() && requested != package {
        return Err(DeviceError::InvalidInput(format!(
            "relaunch requested {requested:?}, connected to {package:?}"
        )));
    }
    match clone {
        Some(0) => Ok(package),
        Some(index) => Err(DeviceError::InvalidInput(format!(
            "cannot relaunch {package} with app_cloned_index={index}: app control only targets the primary profile (0)"
        ))),
        None => Err(DeviceError::InvalidInput(format!(
            "cannot relaunch {package} without a connected clone index"
        ))),
    }
}

// Android's unqualified force-stop may affect all users. Scope both operations
// to the primary profile, and resolve the launcher only inside this package.
pub(crate) fn adb_stop(package: &str) -> [&str; 6] {
    ["shell", "am", "force-stop", "--user", "0", package]
}

pub(crate) fn adb_start(package: &str) -> [&str; 11] {
    [
        "shell", "am", "start", "--user", "0", "-a", "android.intent.action.MAIN",
        "-c", "android.intent.category.LAUNCHER", "-p", package,
    ]
}

fn find_mumu_root_from_dll(dll_path: &Path) -> Option<std::path::PathBuf> {
    let mut cur = dll_path.parent()?;
    for _ in 0..4 {
        if find_mumu_manager(cur).is_some() || find_mumu_adb(cur).is_some() {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
    None
}

fn command_output(mut cmd: Command, label: &str, timeout: Duration) -> Result<Output, DeviceError> {
    let io_error = |e| DeviceError::Io(format!("{label}: {e}"));
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io_error)?;
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = child.stderr.take().expect("piped stderr");
    let out_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        out.read_to_end(&mut buf).map(|_| buf)
    });
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        err.read_to_end(&mut buf).map(|_| buf)
    });
    // Detach pipe readers on timeout so inherited grandchild handles cannot hold the deadline.
    let status = wait_exit(&mut child, label, timeout)?;
    let stdout = out_reader
        .join()
        .map_err(|_| DeviceError::Io(format!("{label}: pipe reader panicked")))?
        .map_err(io_error)?;
    let stderr = err_reader
        .join()
        .map_err(|_| DeviceError::Io(format!("{label}: pipe reader panicked")))?
        .map_err(io_error)?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn wait_exit(child: &mut Child, label: &str, timeout: Duration) -> Result<ExitStatus, DeviceError> {
    let deadline = Instant::now() + timeout;
    let error = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => break DeviceError::Io(format!("{label} timed out after {timeout:?}")),
            Err(e) => break DeviceError::Io(format!("{label}: {e}")),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(error)
}

pub(crate) fn instance_manager(dll_path: &Path) -> Result<PathBuf, DeviceError> {
    find_mumu_root_from_dll(dll_path)
        .and_then(|root| find_mumu_manager(&root))
        .ok_or_else(|| DeviceError::Io("MuMuManager not found for instance control".into()))
}

/// What the manager says about one instance.
pub(crate) fn instance_info(mgr: &Path, index: &str) -> Result<Vec<u8>, DeviceError> {
    let mut cmd = background_command(mgr);
    cmd.args(["info", "-v", index]);
    run_ok(cmd, "MuMuManager info")
}

/// Switch one instance on or off. The emulator started here outlives the command and would keep
/// its pipes open, so the command gets none.
pub(crate) fn instance_power(mgr: &Path, index: &str, action: &str) -> Result<(), DeviceError> {
    let mut cmd = background_command(mgr);
    cmd.args(["control", "-v", index, action]);
    power_ok(cmd, &format!("MuMuManager {action}"), POWER_TIMEOUT)
}

fn power_ok(mut cmd: Command, label: &str, timeout: Duration) -> Result<(), DeviceError> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| DeviceError::Io(format!("{label}: {e}")))?;
    let status = wait_exit(&mut child, label, timeout)?;
    if status.success() { Ok(()) } else { Err(DeviceError::Io(format!("{label} exited with {status}"))) }
}

fn run_ok(cmd: Command, label: &str) -> Result<Vec<u8>, DeviceError> {
    let out = command_output(cmd, label, COMMAND_TIMEOUT)?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(DeviceError::Io(format!(
        "{label} exited with {}: {}",
        out.status,
        stderr.trim()
    )))
}

pub(crate) fn close_mumu_app(
    dll_path: &Path,
    instance_index: i32,
    package: &str,
) -> Result<(), DeviceError> {
    manage_app(dll_path, instance_index, package, false)
}

/// Closes and relaunches `package` on the MuMu instance identified by `dll_path` & `instance_index`.
pub fn relaunch_mumu_app(
    dll_path: &Path,
    instance_index: i32,
    package: &str,
) -> Result<(), DeviceError> {
    manage_app(dll_path, instance_index, package, true)
}

fn manage_app(
    dll_path: &Path,
    instance_index: i32,
    package: &str,
    relaunch: bool,
) -> Result<(), DeviceError> {
    let pkg = validate_android_package(package)?;
    let root = find_mumu_root_from_dll(dll_path).ok_or_else(|| {
        DeviceError::Io(format!(
            "cannot locate MuMu root above {}",
            dll_path.display()
        ))
    })?;
    let idx = instance_index.to_string();
    let mgr = find_mumu_manager(&root)
        .ok_or_else(|| DeviceError::Io("MuMuManager not found for app control".into()))?;
    let mut close_cmd = background_command(&mgr);
    close_cmd.args(["control", "-v", &idx, "app", "close", "-pkg", pkg]);
    if !relaunch {
        return run_ok(close_cmd, "MuMuManager app close").map(drop);
    }
    // A nonzero close status can mean the app was already stopped. A timeout
    // leaves the result unknown, so propagate it before issuing another command.
    command_output(close_cmd, "MuMuManager app close", COMMAND_TIMEOUT)?;
    thread::sleep(Duration::from_millis(800));
    let mut launch_cmd = background_command(&mgr);
    launch_cmd.args(["control", "-v", &idx, "app", "launch", "-pkg", pkg]);
    let launch = command_output(launch_cmd, "MuMuManager app launch", COMMAND_TIMEOUT)?;
    if launch.status.success() {
        return Ok(());
    }
    let adb =
        find_mumu_adb(&root).ok_or_else(|| DeviceError::Io("adb not found for relaunch".into()))?;
    // The fallback only needs the serial. Apply the same timeout
    // without querying per-instance settings.
    let mut info = background_command(&mgr);
    info.args(["info", "-v", "all"]);
    let data = run_ok(info, "MuMuManager info")?;
    let instances = parse_manager_info_json(&String::from_utf8_lossy(&data))?;
    let serial = instances
        .into_iter()
        .find(|i| i.index == instance_index)
        .and_then(|i| i.adb_serial())
        .ok_or_else(|| {
            DeviceError::Io(format!("no ADB serial for MuMu instance {instance_index}"))
        })?;
    let mut stop_cmd = background_command(&adb);
    stop_cmd.args(["-s", &serial]).args(adb_stop(pkg));
    run_ok(stop_cmd, "adb force-stop")?;
    thread::sleep(Duration::from_millis(800));
    let mut start_cmd = background_command(&adb);
    start_cmd.args(["-s", &serial]).args(adb_start(pkg));
    run_ok(start_cmd, "adb start").map(drop)
}

#[cfg(test)]
mod tests {
    use super::{command_output, power_ok, relaunch_target, validate_android_package};
    use std::process::Command;
    use std::time::{Duration, Instant};
    use uma_core::DeviceError;

    const CHILD_MODE: &str = "CURREN_TEST_APP_COMMAND";

    fn test_child(mode: &str) -> Command {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "mumu_app::tests::captures_both_command_pipes",
            "--nocapture",
        ])
        .env(CHILD_MODE, mode);
        cmd
    }

    #[test]
    fn captures_both_command_pipes() {
        const SIZE: usize = 256 * 1024;
        match std::env::var(CHILD_MODE).as_deref() {
            Ok("slow") => return std::thread::sleep(Duration::from_secs(30)),
            Ok("fast") => {
                println!("{}", "x".repeat(SIZE));
                eprintln!("{}", "y".repeat(SIZE));
                return;
            }
            _ => {}
        }
        let out = command_output(test_child("fast"), "fast child", Duration::from_secs(5)).unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains(&"x".repeat(SIZE)));
        assert!(String::from_utf8_lossy(&out.stderr).contains(&"y".repeat(SIZE)));
    }

    #[test]
    fn a_power_command_reports_its_exit_and_its_timeout() {
        power_ok(test_child("fast"), "power", Duration::from_secs(5)).unwrap();
        let mut unknown = Command::new(std::env::current_exe().unwrap());
        unknown.arg("--no-such-option");
        assert!(power_ok(unknown, "power", Duration::from_secs(5)).unwrap_err().to_string().contains("power exited with"));
        let late = power_ok(test_child("slow"), "power", Duration::from_millis(100)).unwrap_err();
        assert!(late.to_string().contains("power timed out"));
    }

    #[test]
    fn kills_slow_command_on_timeout() {
        let start = Instant::now();
        let error = command_output(test_child("slow"), "slow child", Duration::from_millis(100))
            .unwrap_err();
        assert!(matches!(error, DeviceError::Io(msg) if msg.contains("slow child timed out")));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn relaunch_requires_the_connected_primary_installation() {
        for (connected, sibling) in [("game.one", "game.two"), ("game.two", "game.one")] {
            assert!(relaunch_target(connected, Some(0), sibling).is_err());
            for request in ["", connected] {
                assert_eq!(relaunch_target(connected, Some(0), request).unwrap(), connected);
                for clone in [None, Some(-1), Some(1), Some(2)] {
                    assert!(relaunch_target(connected, clone, request).is_err());
                }
            }
        }
        assert!(relaunch_target("", Some(0), "game.one").is_err());
        let error = relaunch_target("game.one", Some(3), "").unwrap_err();
        assert!(error.to_string().contains("app_cloned_index=3"));
    }

    #[test]
    fn validates_android_package_names_strictly() {
        assert_eq!(validate_android_package("com.bilibili.umamusu").unwrap(), "com.bilibili.umamusu");
        assert_eq!(validate_android_package("jp.co.cygames.umamusume").unwrap(), "jp.co.cygames.umamusume");
        for bad in ["", "localhost", ".leading", "trailing.", "a..b", "a.b;calc", "com.app name"] {
            assert!(validate_android_package(bad).is_err(), "expected err for {bad:?}");
        }
    }
}
