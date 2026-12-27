//! Standalone Chromium `--app` discovery and isolated profile launcher.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

/// Candidate browser binary capable of hosting an isolated `--app` window.
#[derive(Debug, Clone)]
pub struct BrowserCandidate {
    pub name: &'static str,
    pub path: PathBuf,
    pub profile_dir_name: &'static str,
}

/// Locates Chrome or Edge for standalone frameless `--app` window fallback.
pub fn find_chromium_app_browser() -> Option<BrowserCandidate> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(val) = std::env::var_os(var) {
            roots.push(PathBuf::from(val));
        }
    }
    let specs = [
        ("Chrome", r"Google\Chrome\Application\chrome.exe", "WebShellChrome"),
        ("Edge", r"Microsoft\Edge\Application\msedge.exe", "WebShellEdge"),
    ];
    for (name, rel, profile_dir_name) in specs {
        for root in &roots {
            let candidate = root.join(rel);
            if candidate.is_file() {
                return Some(BrowserCandidate {
                    name,
                    path: candidate,
                    profile_dir_name,
                });
            }
        }
    }
    None
}

/// Launches an isolated `--app` browser window pointing at `{base_url}/#launch={launch_code}`.
pub fn spawn_browser_app_window(
    browser: &BrowserCandidate,
    base_url: &str,
    launch_code: &str,
) -> std::io::Result<Child> {
    let base_profile = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("curren_studio_webshell"));
    let profile_dir = base_profile
        .join("io.github.eloqian.currenstudio")
        .join(browser.profile_dir_name);
    std::fs::create_dir_all(&profile_dir)?;

    let url = format!("{}/#launch={launch_code}", base_url.trim_end_matches('/'));
    Command::new(&browser.path)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--window-size=1220,820")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-background-mode")
        .arg("--disable-extensions")
        .spawn()
}

/// Waits cleanly for the standalone browser process to close or terminates it on Ctrl+C.
pub fn wait_browser_or_ctrl_c(mut child: Child) {
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CTRL_C: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn handler(_ctrl_type: u32) -> i32 {
            CTRL_C.store(true, Ordering::SeqCst);
            1
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetConsoleCtrlHandler(
                handler_routine: Option<unsafe extern "system" fn(u32) -> i32>,
                add: i32,
            ) -> i32;
        }
        // SAFETY: Installs and removes process-wide console Ctrl+C handler around wait loop.
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
        loop {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => {
                    if CTRL_C.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            }
        }
        // SAFETY: Removes the console Ctrl+C handler registered above.
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 0);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = child.wait();
    }
}
